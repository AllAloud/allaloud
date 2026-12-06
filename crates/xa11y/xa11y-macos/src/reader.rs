//! Narrow desktop-reader adapter: bounded focus queries and notification wakeups.
//! Reuses the vendored exception-safe AX primitives, without screenshot access or a tree cache.
use super::*;
use core_foundation::runloop::{kCFRunLoopDefaultMode, CFRunLoop};

extern "C" {
    fn safe_reader_focus_window(
        app: AXUIElementRef,
        focus: *mut CFTypeRef,
        window: *mut CFTypeRef,
    ) -> i32;
    fn safe_reader_source_attached(source: CFTypeRef) -> bool;
    fn safe_reader_attach_source(source: CFTypeRef) -> bool;
    fn safe_reader_wake_source_create(loop_ref: *mut CFTypeRef, source: *mut CFTypeRef) -> bool;
    fn safe_reader_wake_source_signal(loop_ref: CFTypeRef, source: CFTypeRef) -> bool;
    fn safe_reader_wake_source_retire(source: CFTypeRef);
    fn safe_reader_child_count(element: AXUIElementRef, count: *mut isize) -> i32;
    fn safe_reader_child_page(
        element: AXUIElementRef,
        offset: isize,
        count: isize,
        values: *mut CFArrayRef,
    ) -> i32;
    fn safe_reader_copy_utf16(value: CFTypeRef, count: isize, out: *mut u16) -> bool;
    fn safe_reader_launch_identity(pid: i32, identity: *mut u64) -> bool;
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
    previous_birth: Option<u64>,
    process_generation: u64,
    observer: Option<AXElement>,
    observer_source: Option<AXElement>,
    application_notifications: u8,
    observed_focus: Option<AXElement>,
    focus_notifications: u8,
    focus_retry_after: Option<Instant>,
    previous_focus: Option<AXElement>,
    previous_window: Option<AXElement>,
    focus_generation: u64,
    window_generation: u64,
    observations: ObservationLifetime,
    command_wake: Option<ReaderCommandWake>,
    _thread_affinity: std::marker::PhantomData<std::rc::Rc<()>>,
}

fn object_attr(element: &AXElement, attribute: &str) -> Option<AXElement> {
    let value = AXElement::from_owned(ax_attr(element.as_ptr(), attribute)?);
    unsafe { safe_reader_is_element(value.as_ptr()) }.then_some(value)
}

fn launch_identity(pid: i32) -> Option<u64> {
    let mut identity = 0;
    (unsafe { safe_reader_launch_identity(pid, &mut identity) } && identity != 0)
        .then_some(identity)
}

/// Independently revalidated native structural lease. These numbers are
/// owner-local observations, not C0 IDs or permission to execute commands.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReaderAnchor {
    pub process_generation: u64,
    pub window_generation: u64,
    pub focus_generation: u64,
}

/// Content-free structural observation. Successful capture is NOT a
/// positive ordinary-sensitivity, object revision, composition or input
/// witness. C1 must remain disarmed unless these are established separately.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReaderStructure {
    pub application_pid: i32,
    pub anchor: ReaderAnchor,
}

// One allocation per owner, no native resource or receipt registry.
// The weak receipt cannot retain a retired AX owner or its native handles.
struct ObservationLifetime {
    epoch: std::rc::Rc<std::cell::Cell<Option<u64>>>,
}

impl ObservationLifetime {
    fn new() -> Self {
        Self {
            epoch: std::rc::Rc::new(std::cell::Cell::new(Some(0))),
        }
    }

    fn advance(&self) {
        advance_notice_serial(&self.epoch);
    }

    fn stamp(&self) -> Option<ObservationStamp> {
        Some(ObservationStamp {
            owner: std::rc::Rc::downgrade(&self.epoch),
            epoch: self.epoch.get()?,
        })
    }

    fn matches(&self, stamp: &ObservationStamp) -> bool {
        stamp.owner.upgrade().is_some_and(|owner| {
            std::rc::Rc::ptr_eq(&owner, &self.epoch) && owner.get() == Some(stamp.epoch)
        })
    }

    fn revoke_if_original(&self, stamp: &ObservationStamp) {
        if self.matches(stamp) {
            self.advance();
        }
    }
}

struct ObservationStamp {
    owner: std::rc::Weak<std::cell::Cell<Option<u64>>>,
    epoch: u64,
}

/// A content-free, non-Send receipt of an ORIGINAL structural observation.
/// A receipt is not an AX revision, a sensitivity or an input witness.
/// It only rules out subsequent observed transitions, owner retirement,
/// and replacement observations. Missing/delayed events can still hide
/// transitions; this must never be the sole positive authority.
pub struct ReaderObservationReceipt {
    structure: ReaderStructure,
    stamp: ObservationStamp,
    notice: u64,
}

/// A retained native root for the explicit linked rich fixture. Created
/// only under the caller's original traversal/page reservations. Borrows
/// the original receipt; no clone, Send, arbitrary app or generic revision
/// authority. The adapter must account separately for opaque native storage.
pub struct FixtureRichRoot<'a> {
    reader: &'a ReaderSession,
    receipt: &'a ReaderObservationReceipt,
    root: AXElement,
    extent: usize,
}

impl FixtureRichRoot<'_> {
    pub fn extent(&self) -> usize {
        self.extent
    }

    fn current(&self, allowed: &dyn Fn() -> bool) -> bool {
        allowed()
            && self.reader.revalidate_observation(self.receipt, allowed)
            && self
                .reader
                .fixture_rich_root(self.receipt, allowed)
                .is_ok_and(|(root, extent)| {
                    same(Some(&root), Some(&self.root)) && extent == self.extent
                })
            && allowed()
    }

    /// Read exactly one native paragraph at its original ordinal into
    /// caller-reserved bytes. The fixture declares no name/other field;
    /// verify those attributes rather than manufacturing a role or value.
    pub fn paragraph_into(
        &self,
        ordinal: usize,
        destination: &mut [u8],
        allowed: impl Fn() -> bool,
    ) -> std::result::Result<(usize, usize), ReaderTextError> {
        let mut units = [0u16; 128];
        self.paragraph_into_with_scratch(ordinal, destination, &mut units, allowed)
    }

    /// Same original native acquisition, with caller-owned UTF-16 backing.
    /// The caller must reserve its actual capacity before allocation and
    /// retain that reservation until the final storage owner drains.
    pub fn paragraph_into_with_scratch(
        &self,
        ordinal: usize,
        destination: &mut [u8],
        units: &mut [u16],
        allowed: impl Fn() -> bool,
    ) -> std::result::Result<(usize, usize), ReaderTextError> {
        use ReaderTextError::*;
        let result = (|| {
            if ordinal >= self.extent || destination.len() > 384 || units.len() > 128 {
                return Err(Oversize);
            }
            let guard = || allowed() && self.reader.observation_unrevoked(self.receipt);
            if !self.current(&guard) {
                return Err(Stale);
            }
            let pid = self.receipt.structure().application_pid;
            let (count, children) =
                fixture_fixed_children::<1>(&self.root, pid, ordinal, 1, &guard)?;
            let child = children.into_iter().flatten().next().ok_or(Malformed)?;
            if count != self.extent || !guard() {
                return Err(Stale);
            }
            if !fixture_identifier_matches(&child, format_args!("rich-paragraph-{ordinal}"))? {
                return Err(Stale);
            }
            fixture_rich_role(&child, "AXParagraph", &guard)?;
            if !guard() {
                return Err(Protected);
            }
            let parent = checked_attribute(&child, "AXParent")?;
            if !unsafe { safe_reader_is_element(parent.as_ptr()) }
                || !same(Some(&self.root), Some(&parent))
            {
                return Err(Stale);
            }
            drop(parent);
            if !guard() {
                return Err(Protected);
            }
            let (child_count, _) = fixture_fixed_children::<1>(&child, pid, 0, 1, &guard)?;
            if child_count != 0 {
                return Err(Unsupported);
            }
            fixture_rich_absent(&child, "AXTitle", &guard)?;
            fixture_rich_absent(&child, "AXDescription", &guard)?;
            if !guard() {
                return Err(Protected);
            }
            let value = checked_attribute(&child, "AXValue")?;
            if !guard() {
                return Err(Protected);
            }
            let count = usize::try_from(unsafe { safe_reader_string_length(value.as_ptr()) })
                .map_err(|_| Malformed)?;
            let slice = units.get_mut(..count).ok_or(Oversize)?;
            if !unsafe {
                safe_reader_copy_utf16(value.as_ptr(), count as isize, slice.as_mut_ptr())
            } {
                return Err(Malformed);
            }
            drop(value);
            drop(child);
            if !self.current(&guard) {
                return Err(Stale);
            }
            let length =
                char::decode_utf16(slice.iter().copied()).try_fold(0usize, |n, scalar| {
                    n.checked_add(scalar.map_err(|_| Malformed)?.len_utf8())
                        .ok_or(Oversize)
                })?;
            if length > destination.len() {
                return Err(Oversize);
            }
            let mut written = 0usize;
            for scalar in char::decode_utf16(slice.iter().copied()) {
                let scalar = scalar.map_err(|_| Malformed)?;
                let end = written + scalar.len_utf8();
                scalar.encode_utf8(destination.get_mut(written..end).ok_or(Oversize)?);
                written = end;
            }
            if !guard() {
                return Err(Protected);
            }
            Ok((written, count))
        })();
        if result.is_err() {
            self.reader.retire_observation(self.receipt);
        }
        result
    }
}

fn fixture_rich_role(
    node: &AXElement,
    role: &str,
    allowed: &dyn Fn() -> bool,
) -> std::result::Result<(), ReaderTextError> {
    use ReaderTextError::*;
    if !allowed() {
        return Err(Protected);
    }
    let value = checked_attribute(node, "AXRole")?;
    if !allowed() {
        return Err(Protected);
    }
    if !fixture_matches_literal(&value, role)? {
        return Err(Unsupported);
    }
    drop(value);
    fixture_rich_absent(node, "AXSubrole", allowed)
}

fn fixture_rich_absent(
    node: &AXElement,
    name: &str,
    allowed: &dyn Fn() -> bool,
) -> std::result::Result<(), ReaderTextError> {
    use ReaderTextError::*;
    if !allowed() {
        return Err(Protected);
    }
    let value = checked_attribute(node, name);
    if !allowed() {
        return Err(Protected);
    }
    match value {
        Err(Missing | Unsupported) => Ok(()),
        Ok(value) if fixture_matches_literal(&value, "")? => Ok(()),
        Ok(_) => Err(Unsupported),
        Err(error) => Err(error),
    }
}

impl ReaderObservationReceipt {
    pub fn structure(&self) -> ReaderStructure {
        self.structure
    }
}

fn same(a: Option<&AXElement>, b: Option<&AXElement>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => unsafe { safe_cf_equal(a.as_ptr(), b.as_ptr()) },
        (None, None) => true,
        _ => false,
    }
}

// A callback has no native-data access, allocation, queue or raw Rust
// context pointer. The CFRunLoop source is registered on the actual owner
// thread. A thread-local serial conservatively invalidates all original
// fences on that thread (even if another session caused the notification).
// No inference from the absence of notifications: providers can omit or
// delay them, and an observer registration is not a revision witness.
thread_local! {
    static AX_NOTICE_SERIAL: std::cell::Cell<Option<u64>> =
        const { std::cell::Cell::new(Some(0)) };
}

fn advance_notice_serial(serial: &std::cell::Cell<Option<u64>>) {
    serial.set(serial.get().and_then(|value| value.checked_add(1)));
}

fn notice_serial() -> Option<u64> {
    AX_NOTICE_SERIAL
        .try_with(std::cell::Cell::get)
        .ok()
        .flatten()
}

unsafe extern "C" fn wake(
    _observer: CFTypeRef,
    _element: AXUIElementRef,
    _notification: CFTypeRef,
    _context: *mut c_void,
) {
    let _ = AX_NOTICE_SERIAL.try_with(advance_notice_serial);
}

/// Negative-only evidence, bound by borrowing to the original AX owner.
/// Delivered notifications revoke it permanently. Quiet/unsupported
/// notifications cannot prove object identity, content revision, permission,
/// composition or any effect. Never mint a replacement from a pending request.
pub struct ReaderNoticeFence<'a> {
    reader: &'a ReaderSession,
    anchor: ReaderAnchor,
    serial: u64,
    title_notification_registered: bool,
}

impl ReaderNoticeFence<'_> {
    /// Registration receipt only. It is not evidence of delivery.
    pub fn title_notification_registered(&self) -> bool {
        self.title_notification_registered
    }

    /// Distinguish an actual delivered callback from other loss of authority.
    /// A counter overflow revokes the fence but is not a positive receipt.
    pub fn notification_delivered_since_capture(&self) -> bool {
        notice_serial().is_some_and(|now| now != self.serial)
    }

    pub fn is_unrevoked_for(&self, reader: &ReaderSession, anchor: ReaderAnchor) -> bool {
        std::ptr::eq(self.reader, reader)
            && self.anchor == anchor
            && reader.observer_attached()
            && reader.observed_pid == reader.previous_pid
            && (reader.application_notifications | reader.focus_notifications) != 0
            && notice_serial() == Some(self.serial)
    }
}

// The shared request ledger is the only queue. A CF source signal is
// merely a wake hint, with no native provider calls or original authority.
struct CommandWakeState {
    loop_ref: CFTypeRef,
    source: CFTypeRef,
    live: std::sync::atomic::AtomicBool,
    signals: std::sync::atomic::AtomicU64,
}

// SAFETY: only retained CFRunLoop/CFRunLoopSource references cross threads.
// Their signal/wake and retain/release operations are thread-safe. The
// owner-confined ReaderCommandWake invalidates its source before dropping
// its ownership; no AX handles, raw Rust callback context or content cross.
unsafe impl Send for CommandWakeState {}
unsafe impl Sync for CommandWakeState {}

impl std::task::Wake for CommandWakeState {
    fn wake(self: std::sync::Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &std::sync::Arc<Self>) {
        use std::sync::atomic::Ordering;
        if self.live.load(Ordering::Acquire)
            && unsafe { safe_reader_wake_source_signal(self.loop_ref, self.source) }
        {
            // Diagnostic only, never used to authorize or count commands.
            // A wrapping observation counter is sufficient for bounded
            // fixture comparisons. One atomic operation, no retry loop,
            // and compatible with the vendored crate's Rust 1.88 MSRV.
            self.signals.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl Drop for CommandWakeState {
    fn drop(&mut self) {
        // Owner already invalidated the source; last shared waker only
        // releases retained CF wake objects, not native AX ownership.
        unsafe {
            safe_cf_release(self.source);
            safe_cf_release(self.loop_ref);
        }
    }
}

struct ReaderCommandWake {
    shared: std::sync::Arc<CommandWakeState>,
    _owner: std::marker::PhantomData<std::rc::Rc<()>>,
}

impl ReaderCommandWake {
    fn new() -> std::result::Result<Self, ReaderTextError> {
        let mut loop_ref = std::ptr::null();
        let mut source = std::ptr::null();
        if !unsafe { safe_reader_wake_source_create(&mut loop_ref, &mut source) }
            || loop_ref.is_null()
            || source.is_null()
        {
            return Err(ReaderTextError::Unavailable);
        }
        Ok(Self {
            shared: std::sync::Arc::new(CommandWakeState {
                loop_ref,
                source,
                live: std::sync::atomic::AtomicBool::new(true),
                signals: std::sync::atomic::AtomicU64::new(0),
            }),
            _owner: std::marker::PhantomData,
        })
    }

    fn waker(&self) -> std::task::Waker {
        std::task::Waker::from(self.shared.clone())
    }

    fn signal_count(&self) -> u64 {
        self.shared
            .signals
            .load(std::sync::atomic::Ordering::Relaxed)
    }
}

impl Drop for ReaderCommandWake {
    fn drop(&mut self) {
        self.shared
            .live
            .store(false, std::sync::atomic::Ordering::Release);
        unsafe { safe_reader_wake_source_retire(self.shared.source) };
    }
}

impl ReaderSession {
    pub fn new() -> Result<Self> {
        // Initialize the owner-thread counter before any native observer
        // source can invoke its allocation-free callback.
        let _ = notice_serial();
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
            previous_birth: None,
            process_generation: 0,
            observer: None,
            observer_source: None,
            application_notifications: 0,
            observed_focus: None,
            focus_notifications: 0,
            focus_retry_after: None,
            previous_focus: None,
            previous_window: None,
            focus_generation: 0,
            window_generation: 0,
            observations: ObservationLifetime::new(),
            command_wake: None,
            _thread_affinity: std::marker::PhantomData,
        })
    }

    fn observe(&mut self, pid: i32, app: &AXElement) {
        if self.observer.is_some() && !self.observer_attached() {
            // A detached source cannot retain original observation
            // authority. Local retirement avoids new remote removals.
            self.observed_focus = None;
            self.focus_notifications = 0;
            self.focus_retry_after = None;
            self.release_observer();
        }
        if pid == self.observed_pid
            && (self.observer_attached()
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
        // Support is application-specific. Do not discard supported notifications merely
        // because another notification is unsupported.
        for (index, name) in [
            "AXFocusedUIElementChanged",
            "AXFocusedWindowChanged",
            "AXValueChanged",
            "AXSelectedChildrenChanged",
            "AXSelectedTextChanged",
        ]
        .into_iter()
        .enumerate()
        {
            let notification = CFString::new(name);
            let status = unsafe {
                safe_ax_observer_add_notification(
                    observer.as_ptr(),
                    app.as_ptr(),
                    notification.as_concrete_TypeRef() as CFTypeRef,
                    std::ptr::null_mut(),
                )
            };
            if status == AX_ERROR_SUCCESS {
                self.application_notifications |= 1u8 << index;
            }
        }
        // Even if app notifications are unsupported, an individual element
        // may support them. Keep the single owner source.
        let source = unsafe { safe_ax_observer_get_run_loop_source(observer.as_ptr()) };
        if !source.is_null() && unsafe { safe_reader_attach_source(source) } {
            self.observer_source = Some(AXElement::from_borrowed(source));
            self.observer = Some(observer);
        } else {
            self.application_notifications = 0;
        }
    }

    // Local Core Foundation membership check; no AX provider query,
    // callback dispatch, or positive revision evidence.
    fn observer_attached(&self) -> bool {
        self.observer.is_some()
            && self
                .observer_source
                .as_ref()
                .is_some_and(|source| unsafe { safe_reader_source_attached(source.as_ptr()) })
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
        self.observations.advance();
        let old = self.observed_focus.take();
        let registered = std::mem::take(&mut self.focus_notifications);
        self.focus_retry_after = None;
        let mut removal_failed = false;
        if let (Some(observer), Some(old)) = (self.observer.as_ref(), old) {
            for (index, name) in ["AXValueChanged", "AXSelectedTextChanged", "AXTitleChanged"]
                .into_iter()
                .enumerate()
            {
                if registered & (1u8 << index) != 0 {
                    let notification = CFString::new(name);
                    // The element may have disappeared; removing the local
                    // observer source on app switch/drop is still mandatory.
                    let status = unsafe {
                        safe_ax_observer_remove_notification(
                            observer.as_ptr(),
                            old.as_ptr(),
                            notification.as_concrete_TypeRef() as CFTypeRef,
                        )
                    };
                    removal_failed |= status != AX_ERROR_SUCCESS;
                }
            }
        }
        if removal_failed {
            // Failed native removal cannot be treated as proof of cleanup.
            // Drop the entire source and observer rather than adding more
            // registrations on an owner with uncertain remote subscriptions.
            self.release_observer();
            self.observer_retry_after = Some(Instant::now() + Duration::from_secs(2));
        }
    }

    /// Bind the actual owner's existing C1 wake port. The waker cannot
    /// admit commands or acquire native facts. Always inspect the original
    /// shared ledger after registering and waking; signals may coalesce.
    pub fn command_waker(&mut self) -> std::result::Result<std::task::Waker, ReaderTextError> {
        if self.command_wake.is_none() {
            self.command_wake = Some(ReaderCommandWake::new()?);
        }
        self.command_wake
            .as_ref()
            .map(ReaderCommandWake::waker)
            .ok_or(ReaderTextError::Unavailable)
    }

    /// Content-free diagnostic count of successful native wake signals.
    /// Not a command count, a delivery receipt, or a provider witness.
    pub fn command_wake_signal_count(&self) -> Option<u64> {
        self.command_wake
            .as_ref()
            .map(ReaderCommandWake::signal_count)
    }

    pub fn retire_command_waker(&mut self) {
        self.command_wake = None;
    }

    /// Sleep at most one poll interval; notifications or the registered
    /// command source can wake the existing native loop earlier.
    pub fn wait(&self, interval: Duration) {
        if self.observer.is_some() || self.command_wake.is_some() {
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

    /// Revalidate the owner-confined leases after additional native IPC work.
    /// A matching PID alone does not establish focus or window identity.
    pub fn focus_is_current(&self, focus_generation: u64, window_generation: u64) -> bool {
        if focus_generation == 0
            || window_generation == 0
            || focus_generation != self.focus_generation
            || window_generation != self.window_generation
            || self.previous_focus.is_none()
            || !reader_accessibility_trusted()
        {
            return false;
        }
        let Some((pid, app)) = self.focused_application() else {
            return false;
        };
        if pid != self.previous_pid || launch_identity(pid) != self.previous_birth {
            return false;
        }
        let focus = object_attr(&app, "AXFocusedUIElement");
        let window = object_attr(&app, "AXFocusedWindow");
        same(self.previous_focus.as_ref(), focus.as_ref())
            && same(self.previous_window.as_ref(), window.as_ref())
            && self.focused_pid() == Some(pid)
            && launch_identity(pid) == self.previous_birth
            && reader_accessibility_trusted()
    }

    /// Stronger structural anchor for shared focus-scope translation. Missing
    /// window or process lifetime evidence is not a usable typed scope.
    pub fn verified_anchor(
        &self,
        focus_generation: u64,
        window_generation: u64,
    ) -> Option<ReaderAnchor> {
        let original_focus = self.previous_focus.as_ref()?;
        let original_window = self.previous_window.as_ref()?;
        if focus_generation == 0
            || window_generation == 0
            || focus_generation != self.focus_generation
            || window_generation != self.window_generation
            || self.previous_birth.is_none()
            || self.process_generation == 0
            || !reader_accessibility_trusted()
        {
            return None;
        }
        let (pid, app) = self.focused_application()?;
        if pid != self.previous_pid || launch_identity(pid) != self.previous_birth {
            return None;
        }
        // The typed anchor requires both native handles. Use the same
        // strict two-attribute boundary as the native scalar acquisition.
        // No fallback to an absent window or replacement target.
        let (focus, window) = checked_focus_window(&app).ok()?;
        for element in [original_window, &focus, &window] {
            let mut owner = 0;
            if unsafe { safe_ax_get_pid(element.as_ptr(), &mut owner) } != AX_ERROR_SUCCESS
                || owner != pid
            {
                return None;
            }
        }
        if !same(Some(original_focus), Some(&focus))
            || !same(Some(original_window), Some(&window))
            || self.focused_pid() != Some(pid)
            || launch_identity(pid) != self.previous_birth
            || !reader_accessibility_trusted()
        {
            return None;
        }
        Some(ReaderAnchor {
            process_generation: self.process_generation,
            window_generation,
            focus_generation,
        })
    }

    /// Capture a negative notification fence at ORIGINAL observation time,
    /// not when a queued request is serviced. Only useful alongside
    /// independently established positive authority and privacy policy.
    pub fn capture_notice_fence(
        &self,
        anchor: ReaderAnchor,
        allowed: impl Fn() -> bool,
    ) -> Option<ReaderNoticeFence<'_>> {
        if !allowed() {
            return None;
        }
        let serial = notice_serial()?;
        let fence = ReaderNoticeFence {
            reader: self,
            anchor,
            serial,
            title_notification_registered: self.focus_notifications & (1 << 2) != 0,
        };
        if !fence.is_unrevoked_for(self, anchor)
            || self.verified_anchor(anchor.focus_generation, anchor.window_generation)
                != Some(anchor)
            || !allowed()
            || !fence.is_unrevoked_for(self, anchor)
        {
            return None;
        }
        Some(fence)
    }

    /// Lab-only structural diagnostics for a caller-authorized synthetic fixture.
    /// No text, names, window titles, tree dumps, or activation is performed.
    pub fn application_focus_available(&self, pid: i32) -> (bool, bool) {
        if !reader_accessibility_trusted()
            || !crate::reader_application_matches(pid, &["org.allaloud.validation"])
            || self.focused_pid() != Some(pid)
        {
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
        self.read_window_guarded(generation, || true)
    }

    pub fn read_window_guarded(
        &self,
        generation: u64,
        allowed: impl Fn() -> bool,
    ) -> Option<Vec<ElementData>> {
        const MAX_NODES: usize = 64;
        const MAX_DEPTH: usize = 12;
        let deadline = Instant::now() + Duration::from_millis(600);
        if !allowed()
            || generation != self.window_generation
            || generation == 0
            || !reader_accessibility_trusted()
        {
            return None;
        }
        let old = self.previous_window.as_ref()?;
        let (pid, app) = self.focused_application()?;
        if pid != self.previous_pid || launch_identity(pid) != self.previous_birth {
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
            if !allowed()
                || Instant::now() >= deadline
                || depth > MAX_DEPTH
                || visited.len() >= MAX_NODES
            {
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
        if current_pid != pid || launch_identity(pid) != self.previous_birth {
            return None;
        }
        let current_window = object_attr(&current_app, "AXFocusedWindow")?;
        if !allowed()
            || Instant::now() >= deadline
            || !reader_accessibility_trusted()
            || !same(Some(old), Some(&current_window))
        {
            return None;
        }
        Some(result)
    }

    pub fn snapshot(&mut self) -> Option<ReaderFocus> {
        self.snapshot_scoped(None, &|| true)
    }

    /// Runtime-only content gate, evaluated on the AX owner before acquiring
    /// attributes and again before accepting the snapshot. The caller supplies
    /// its platform permission/secure-input policy. No callback is retained.
    pub fn snapshot_guarded(&mut self, allowed: impl Fn() -> bool) -> Option<ReaderFocus> {
        self.snapshot_scoped(None, &allowed)
    }

    /// For fixture tools: refuse other applications before collecting control attributes.
    pub fn snapshot_for_pid(&mut self, pid: i32) -> Option<ReaderFocus> {
        self.snapshot_scoped(Some(pid), &|| true)
    }

    /// Fixture-only variant exercising the runtime's content gate without
    /// ever acquiring data from a different foreground application.
    pub fn snapshot_for_pid_guarded(
        &mut self,
        pid: i32,
        allowed: impl Fn() -> bool,
    ) -> Option<ReaderFocus> {
        self.snapshot_scoped(Some(pid), &allowed)
    }

    fn snapshot_scoped(
        &mut self,
        expected_pid: Option<i32>,
        allowed: &dyn Fn() -> bool,
    ) -> Option<ReaderFocus> {
        let result = if !allowed()
            || expected_pid.is_some_and(|pid| {
                !crate::reader_application_matches(pid, &["org.allaloud.validation"])
            }) {
            None
        } else {
            self.acquire_snapshot(expected_pid, allowed)
        };
        if result.is_none() {
            self.retire_local_observation();
        }
        result
    }

    fn retire_local_observation(&mut self) {
        self.retire_command_waker();
        self.observations.advance();
        self.previous_focus = None;
        self.previous_window = None;
        self.previous_pid = 0;
        self.previous_birth = None;
        // Do not perform remote notification-removal IPC after a failed
        // acquisition or uncertain provider transition. Retire local
        // registrations; no old scope is reusable.
        if self.observer.is_some() {
            self.observer_retry_after = Some(Instant::now() + Duration::from_secs(2));
        }
        self.observed_focus = None;
        self.focus_notifications = 0;
        self.focus_retry_after = None;
        self.release_observer();
    }

    fn commit_structure(
        &mut self,
        pid: i32,
        birth: Option<u64>,
        focus: AXElement,
        window: Option<AXElement>,
    ) -> Option<ReaderAnchor> {
        let process_changed = self.previous_pid != pid || self.previous_birth != birth;
        let process_generation = if process_changed {
            self.process_generation.checked_add(1)?
        } else {
            self.process_generation
        };
        let focus_generation =
            if process_changed || !same(self.previous_focus.as_ref(), Some(&focus)) {
                self.focus_generation.checked_add(1)?
            } else {
                self.focus_generation
            };
        let window_generation =
            if process_changed || !same(self.previous_window.as_ref(), window.as_ref()) {
                self.window_generation.checked_add(1)?
            } else {
                self.window_generation
            };
        // A fresh capture supersedes a previous receipt even if the
        // native structural IDs happen to be unchanged.
        self.observations.advance();
        self.process_generation = process_generation;
        self.focus_generation = focus_generation;
        self.window_generation = window_generation;
        self.previous_focus = Some(focus);
        self.previous_window = window;
        self.previous_pid = pid;
        self.previous_birth = birth;
        Some(ReaderAnchor {
            process_generation,
            window_generation,
            focus_generation,
        })
    }

    /// Generic desktop structural acquisition. No AXTitle, AXDescription,
    /// AXValue, selection, window title or text reads. The caller supplies
    /// its actual privacy/secure-input policy. Missing positive lifetime
    /// or conflicting identity fails closed; ordinary sensitivity remains
    /// UNKNOWN even on success.
    pub fn structure_guarded(
        &mut self,
        allowed: impl Fn() -> bool,
    ) -> std::result::Result<ReaderStructure, ReaderTextError> {
        self.structure_scoped(None, &allowed)
    }

    /// Explicit synthetic fixture variant. Refuse other provider PIDs
    /// before acquiring any target metadata.
    pub fn structure_for_pid_guarded(
        &mut self,
        pid: i32,
        allowed: impl Fn() -> bool,
    ) -> std::result::Result<ReaderStructure, ReaderTextError> {
        self.structure_scoped(Some(pid), &allowed)
    }

    /// Begin a new content-free structural observation with a negative-only
    /// receipt. This is additive; the legacy and passive polling interfaces
    /// remain unchanged. Required focus/window notification registrations
    /// must be present; no claim of reliable delivery follows.
    pub fn structure_observation_guarded(
        &mut self,
        allowed: impl Fn() -> bool,
    ) -> std::result::Result<ReaderObservationReceipt, ReaderTextError> {
        self.structure_observation_scoped(None, &allowed)
    }

    pub fn structure_observation_for_pid_guarded(
        &mut self,
        pid: i32,
        allowed: impl Fn() -> bool,
    ) -> std::result::Result<ReaderObservationReceipt, ReaderTextError> {
        self.structure_observation_scoped(Some(pid), &allowed)
    }

    fn structure_observation_scoped(
        &mut self,
        expected_pid: Option<i32>,
        allowed: &dyn Fn() -> bool,
    ) -> std::result::Result<ReaderObservationReceipt, ReaderTextError> {
        use ReaderTextError::*;
        let notice = notice_serial().ok_or(Stale)?;
        let structure = self.structure_scoped(expected_pid, allowed)?;
        let result = (|| {
            if !allowed() {
                return Err(Protected);
            }
            if notice_serial() != Some(notice) {
                return Err(Stale);
            }
            if !self.structural_notifications_registered() {
                return Err(Unsupported);
            }
            let stamp = self.observations.stamp().ok_or(Stale)?;
            Ok(ReaderObservationReceipt {
                structure,
                stamp,
                notice,
            })
        })();
        if result.is_err() {
            self.retire_local_observation();
        }
        result
    }

    fn structural_notifications_registered(&self) -> bool {
        self.observer_attached()
            && self.observed_pid == self.previous_pid
            && self.application_notifications & 0b11 == 0b11
    }

    /// Pure owner-local negative fence. No IPC, content or re-registration.
    pub fn observation_unrevoked(&self, receipt: &ReaderObservationReceipt) -> bool {
        self.observations.matches(&receipt.stamp)
            && notice_serial() == Some(receipt.notice)
            && self.structural_notifications_registered()
            && receipt.structure.application_pid == self.previous_pid
            && self.previous_birth.is_some()
            && self.previous_focus.is_some()
            && self.previous_window.is_some()
            && receipt.structure.anchor
                == ReaderAnchor {
                    process_generation: self.process_generation,
                    window_generation: self.window_generation,
                    focus_generation: self.focus_generation,
                }
    }

    /// Permanently retire only the original owner observation. No native
    /// calls, fresh capture, or modification of an independent successor.
    pub fn retire_observation(&self, receipt: &ReaderObservationReceipt) {
        self.observations.revoke_if_original(&receipt.stamp);
    }

    /// Revalidate the original structure and caller's privacy policy, with
    /// the receipt checked before and after native IPC. No retarget/retry or
    /// fresh receipt can be minted here. A failed original revalidation
    /// permanently revokes only that receipt, never a successor's stamp.
    pub fn revalidate_observation(
        &self,
        receipt: &ReaderObservationReceipt,
        allowed: impl Fn() -> bool,
    ) -> bool {
        let anchor = receipt.structure.anchor;
        let valid = allowed()
            && self.observation_unrevoked(receipt)
            && crate::reader_frontmost_pid() == Some(receipt.structure.application_pid)
            && self.verified_anchor(anchor.focus_generation, anchor.window_generation)
                == Some(anchor)
            && crate::reader_frontmost_pid() == Some(receipt.structure.application_pid)
            && allowed()
            && self.observation_unrevoked(receipt);
        if !valid {
            self.observations.revoke_if_original(&receipt.stamp);
        }
        valid
    }

    fn structure_scoped(
        &mut self,
        expected_pid: Option<i32>,
        allowed: &dyn Fn() -> bool,
    ) -> std::result::Result<ReaderStructure, ReaderTextError> {
        use ReaderTextError::*;
        let result = if !allowed() {
            Err(Protected)
        } else if expected_pid.is_some_and(|pid| {
            !crate::reader_application_matches(pid, &["org.allaloud.validation"])
        }) {
            Err(Stale)
        } else {
            self.acquire_structure(expected_pid, allowed)
        };
        if result.is_err() {
            self.retire_local_observation();
        }
        result
    }

    fn acquire_structure(
        &mut self,
        expected_pid: Option<i32>,
        allowed: &dyn Fn() -> bool,
    ) -> std::result::Result<ReaderStructure, ReaderTextError> {
        use ReaderTextError::*;
        if !reader_accessibility_trusted() {
            return Err(PermissionDenied);
        }
        if !allowed() {
            return Err(Protected);
        }
        let (pid, app) = self.focused_application().ok_or(Unavailable)?;
        if expected_pid.is_some_and(|expected| expected != pid)
            || crate::reader_frontmost_pid() != Some(pid)
        {
            return Err(Stale);
        }
        let birth = launch_identity(pid).ok_or(Stale)?;
        if self.previous_pid != 0
            && (self.previous_pid != pid || self.previous_birth != Some(birth))
        {
            let reused_pid = self.previous_pid == pid;
            self.retire_local_observation();
            if reused_pid {
                self.observer_retry_after = None;
                self.observed_pid = 0;
            }
        }
        if !allowed() {
            return Err(Protected);
        }
        let (focus, window) = checked_focus_window(&app)?;
        for native in [&app, &focus, &window] {
            let mut owner = 0;
            if !unsafe { safe_reader_is_element(native.as_ptr()) }
                || unsafe { safe_ax_get_pid(native.as_ptr(), &mut owner) } != AX_ERROR_SUCCESS
                || owner != pid
            {
                return Err(Stale);
            }
        }
        if !allowed() {
            return Err(Protected);
        }
        // Negative-only: recognize explicit secure role/subrole; absent or
        // unsupported metadata never becomes positive ordinary authority.
        for name in ["AXRole", "AXSubrole"] {
            if !allowed() {
                return Err(Protected);
            }
            match checked_attribute(&focus, name) {
                Ok(value) if fixture_matches_literal(&value, "AXSecureTextField")? => {
                    return Err(Protected)
                }
                Ok(_) | Err(Missing | Unsupported) => {}
                Err(error) => return Err(error),
            }
        }
        if !allowed() {
            return Err(Protected);
        }
        self.observe(pid, &app);
        self.observe_focus(&focus);
        let (current_pid, current_app) = self.focused_application().ok_or(Unavailable)?;
        if current_pid != pid || launch_identity(pid) != Some(birth) {
            return Err(Stale);
        }
        let (current_focus, current_window) = checked_focus_window(&current_app)?;
        if !same(Some(&focus), Some(&current_focus))
            || !same(Some(&window), Some(&current_window))
            || crate::reader_frontmost_pid() != Some(pid)
            || launch_identity(pid) != Some(birth)
        {
            return Err(Stale);
        }
        if !reader_accessibility_trusted() {
            return Err(PermissionDenied);
        }
        if !allowed() {
            return Err(Protected);
        }
        let anchor = self
            .commit_structure(pid, Some(birth), focus, Some(window))
            .ok_or(Stale)?;
        Ok(ReaderStructure {
            application_pid: pid,
            anchor,
        })
    }

    fn acquire_snapshot(
        &mut self,
        expected_pid: Option<i32>,
        allowed: &dyn Fn() -> bool,
    ) -> Option<ReaderFocus> {
        if !reader_accessibility_trusted() {
            self.remove_observer();
            self.observed_pid = 0;
            return None;
        }
        let (pid, app) = self.focused_application()?;
        if expected_pid.is_some_and(|expected| expected != pid) {
            return None;
        }
        let birth = launch_identity(pid);
        // A reused PID with different positive lifetime evidence must not
        // keep the prior observer. Remove the local source without remote IPC.
        if pid == self.previous_pid && birth != self.previous_birth {
            self.observed_focus = None;
            self.focus_notifications = 0;
            self.focus_retry_after = None;
            self.observer_retry_after = None;
            self.release_observer();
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
        if !allowed() {
            return None;
        }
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
        if !allowed() {
            return None;
        }
        let application_name = ax_string(app.as_ptr(), "AXTitle");
        let window_title = window
            .as_ref()
            .and_then(|w| ax_string(w.as_ptr(), "AXTitle"));
        let (current_pid, current_app) = self.focused_application()?;
        if current_pid != pid || launch_identity(pid) != birth {
            return None;
        }
        let current_focus = object_attr(&current_app, "AXFocusedUIElement")?;
        let current_window = object_attr(&current_app, "AXFocusedWindow");
        if !allowed()
            || !reader_accessibility_trusted()
            || launch_identity(pid) != birth
            || !same(Some(&focus), Some(&current_focus))
            || !same(window.as_ref(), current_window.as_ref())
        {
            return None;
        }
        self.commit_structure(pid, birth, focus, window)?;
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

/// Native acquisition status for the legacy pilot. No raw provider values
/// escape through diagnostics; C3 will map these into the shared Fact model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReaderTextError {
    PermissionDenied,
    Stale,
    Unsupported,
    Missing,
    Protected,
    Oversize,
    Malformed,
    Unavailable,
}

fn text_error(status: i32) -> ReaderTextError {
    match status {
        -25211 => ReaderTextError::PermissionDenied,
        AX_ERROR_ATTRIBUTE_UNSUPPORTED | AX_ERROR_NOT_IMPLEMENTED | -25213 => {
            ReaderTextError::Unsupported
        }
        AX_ERROR_NO_VALUE => ReaderTextError::Missing,
        AX_ERROR_INVALID_UI_ELEMENT => ReaderTextError::Stale,
        // kAXErrorCannotComplete includes timeouts and other transient
        // provider errors. Do not claim an exact timeout from this status.
        _ => ReaderTextError::Unavailable,
    }
}

fn checked_attribute(
    element: &AXElement,
    name: &str,
) -> std::result::Result<AXElement, ReaderTextError> {
    let name = CFString::new(name);
    let mut raw: CFTypeRef = std::ptr::null();
    let status = ffi_copy_attribute_value(
        element.as_ptr(),
        name.as_concrete_TypeRef() as CFTypeRef,
        &mut raw,
    );
    let value = AXElement::from_owned(raw);
    if status != AX_ERROR_SUCCESS {
        return Err(text_error(status));
    }
    if value.is_null() {
        return Err(ReaderTextError::Missing);
    }
    Ok(value)
}

// Request exactly two structural attributes in one native call. Both
// handles must be returned as AX elements by the exception-safe wrapper;
// failure retires this observation, never retries separate attributes.
fn checked_focus_window(
    app: &AXElement,
) -> std::result::Result<(AXElement, AXElement), ReaderTextError> {
    let mut raw_focus = std::ptr::null();
    let mut raw_window = std::ptr::null();
    let status = unsafe { safe_reader_focus_window(app.as_ptr(), &mut raw_focus, &mut raw_window) };
    let focus = AXElement::from_owned(raw_focus);
    let window = AXElement::from_owned(raw_window);
    if status != AX_ERROR_SUCCESS {
        eprintln!("Native AX focused pair status={status}");
        return Err(text_error(status));
    }
    if focus.is_null()
        || window.is_null()
        || !unsafe {
            safe_reader_is_element(focus.as_ptr()) && safe_reader_is_element(window.as_ptr())
        }
    {
        return Err(ReaderTextError::Malformed);
    }
    Ok((focus, window))
}

fn checked_count(element: &AXElement) -> std::result::Result<usize, ReaderTextError> {
    let value = checked_attribute(element, "AXNumberOfCharacters")?;
    let mut count = 0i64;
    if unsafe {
        safe_cf_get_type_id(value.as_ptr()) != safe_cf_number_get_type_id()
            || !safe_cf_number_get_value(
                value.as_ptr(),
                CF_NUMBER_SINT64,
                (&mut count as *mut i64).cast(),
            )
    } {
        return Err(ReaderTextError::Malformed);
    }
    usize::try_from(count).map_err(|_| ReaderTextError::Malformed)
}

fn checked_range(element: &AXElement) -> std::result::Result<NativeRange, ReaderTextError> {
    extract_range(&checked_attribute(element, "AXSelectedTextRange")?)
        .ok_or(ReaderTextError::Malformed)
}

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct NativeRange {
    location: isize,
    length: isize,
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

fn read_bounded_text(
    focus: &AXElement,
    count: usize,
    allowed: &dyn Fn() -> bool,
) -> std::result::Result<String, ReaderTextError> {
    use ReaderTextError::*;
    if !allowed() {
        return Err(Protected);
    }
    if count == 0 {
        return Ok(String::new());
    }
    let range = AXElement::from_owned(unsafe {
        safe_ax_value_create_cf_range(0, isize::try_from(count).map_err(|_| Malformed)?)
    });
    if range.is_null() {
        return Err(Unavailable);
    }
    if !allowed() {
        return Err(Protected);
    }
    let result = parameterized(focus, "AXStringForRange", range.as_ptr());
    if !allowed() {
        return Err(Protected);
    }
    match result {
        Ok(value) => {
            let text = bounded_string(&value, count).ok_or(Malformed)?;
            if !allowed() {
                return Err(Protected);
            }
            Ok(text)
        }
        // Only missing/unsupported parameterized API permits fallback, never
        // transient errors or denied permission. Caller already bounds count.
        Err(
            AX_ERROR_ATTRIBUTE_UNSUPPORTED | AX_ERROR_NOT_IMPLEMENTED | AX_ERROR_NO_VALUE | -25213,
        ) => {
            if !allowed() {
                return Err(Protected);
            }
            let value = checked_attribute(focus, "AXValue")?;
            if !allowed() {
                return Err(Protected);
            }
            let text = bounded_string(&value, count).ok_or(Malformed)?;
            if !allowed() {
                return Err(Protected);
            }
            Ok(text)
        }
        Err(status) => Err(text_error(status)),
    }
}

fn visual_line_checked(
    focus: &AXElement,
    caret: usize,
    count: usize,
    allowed: &dyn Fn() -> bool,
) -> std::result::Result<(usize, usize), ReaderTextError> {
    use ReaderTextError::*;
    if !allowed() {
        return Err(Protected);
    }
    let index = CFNumber::from(i64::try_from(caret).map_err(|_| Malformed)?);
    let line = parameterized(
        focus,
        "AXLineForIndex",
        index.as_concrete_TypeRef() as CFTypeRef,
    )
    .map_err(text_error)?;
    if !allowed() {
        return Err(Protected);
    }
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
        return Err(Malformed);
    }
    if !allowed() {
        return Err(Protected);
    }
    let value = parameterized(focus, "AXRangeForLine", line.as_ptr()).map_err(text_error)?;
    if !allowed() {
        return Err(Protected);
    }
    let range = extract_range(&value).ok_or(Malformed)?;
    let start = usize::try_from(range.location).map_err(|_| Malformed)?;
    let len = usize::try_from(range.length).map_err(|_| Malformed)?;
    let end = start.checked_add(len).ok_or(Malformed)?;
    if start <= caret && caret <= end && end <= count {
        Ok((start, len))
    } else {
        Err(Malformed)
    }
}

impl ReaderSession {
    fn remove_observer(&mut self) {
        self.remove_focus_observer();
        self.release_observer();
    }

    fn release_observer(&mut self) {
        self.observations.advance();
        if let Some(source) = self.observer_source.take() {
            unsafe { safe_cf_run_loop_remove_source(source.as_ptr()) };
        }
        self.observer = None;
        self.application_notifications = 0;
    }

    // Re-resolve an explicitly scoped synthetic fixture target. No generic
    // runtime AOM identity is accepted here; this is not a C3 action port.
    fn fixture_focus(&self, pid: i32, generation: u64) -> Option<AXElement> {
        self.fixture_focus_checked(pid, generation).ok()
    }

    // Keep the same original identity and privacy requirements, but retain
    // the exact native lookup failure rather than collapsing every outcome
    // to None. Only content-free stages and native error classes are exposed.
    fn fixture_focus_checked(
        &self,
        pid: i32,
        generation: u64,
    ) -> std::result::Result<AXElement, (&'static str, ReaderTextError)> {
        use ReaderTextError::*;
        if generation == 0 || generation != self.focus_generation || self.previous_pid != pid {
            return Err(("original-generation", Stale));
        }
        if self.previous_birth.is_none() || launch_identity(pid) != self.previous_birth {
            return Err(("original-process", Stale));
        }
        if !reader_accessibility_trusted() {
            return Err(("permission", PermissionDenied));
        }
        if !crate::reader_application_matches(pid, &["org.allaloud.validation"]) {
            return Err(("fixture-identity", Stale));
        }
        if crate::reader_frontmost_pid() != Some(pid) {
            return Err(("foreground", Stale));
        }
        let old = self
            .previous_focus
            .as_ref()
            .ok_or(("original-focus", Stale))?;
        let old_window = self
            .previous_window
            .as_ref()
            .ok_or(("original-window", Stale))?;
        let (current_pid, app) = self
            .focused_application()
            .ok_or(("focused-application", Unavailable))?;
        if current_pid != pid {
            return Err(("focused-pid", Stale));
        }
        let (focus, window) =
            checked_focus_window(&app).map_err(|error| ("focus-window-pair", error))?;
        if !same(Some(old), Some(&focus)) {
            return Err(("focus-identity", Stale));
        }
        if !same(Some(old_window), Some(&window)) {
            return Err(("window-identity", Stale));
        }
        for element in [&focus, &window] {
            let mut owner = 0;
            let status = unsafe { safe_ax_get_pid(element.as_ptr(), &mut owner) };
            if status != AX_ERROR_SUCCESS {
                return Err(("target-pid-query", text_error(status)));
            }
            if owner != pid {
                return Err(("target-owner", Stale));
            }
        }
        if crate::reader_frontmost_pid() != Some(pid) || launch_identity(pid) != self.previous_birth
        {
            return Err(("post-native-identity", Stale));
        }
        if !reader_accessibility_trusted() {
            return Err(("post-native-permission", PermissionDenied));
        }
        Ok(focus)
    }

    /// Positive root identification for the independently journaled
    /// synthetic scalar fixture ONLY. Stable AX focus/name is not a
    /// general revision witness. The caller must verify the separate
    /// original provider journal before and after this observation.
    pub fn fixture_scalar_root_matches(
        &self,
        pid: i32,
        anchor: ReaderAnchor,
        allowed: impl Fn() -> bool,
    ) -> bool {
        if !allowed()
            || self.verified_anchor(anchor.focus_generation, anchor.window_generation)
                != Some(anchor)
        {
            return false;
        }
        let Ok(focus) = self.fixture_scalar_target(pid, anchor.focus_generation, &allowed) else {
            return false;
        };
        if !allowed() || fixture_ordinary_role(&focus) != Ok(Role::Button) {
            return false;
        }
        let identifier = checked_attribute(&focus, "AXIdentifier")
            .and_then(|value| fixture_matches_literal(&value, "allaloud.fixture.scalar-button"));
        identifier == Ok(true)
            && allowed()
            && self.verified_anchor(anchor.focus_generation, anchor.window_generation)
                == Some(anchor)
            && allowed()
    }

    /// Fresh scalar acquisition on the original synthetic fixture focus.
    /// This does not read the general snapshot, AXValue, or the document.
    /// The caller owns the shared request reservation and deadline.
    pub fn fixture_scalar_role(
        &self,
        pid: i32,
        generation: u64,
        allowed: impl Fn() -> bool,
    ) -> std::result::Result<Role, ReaderTextError> {
        let focus = self.fixture_scalar_target(pid, generation, &allowed)?;
        let role = fixture_ordinary_role(&focus)?;
        if !allowed() {
            return Err(ReaderTextError::Protected);
        }
        let after = self.fixture_scalar_target(pid, generation, &allowed)?;
        if !same(Some(&focus), Some(&after)) || fixture_ordinary_role(&after)? != role {
            return Err(ReaderTextError::Stale);
        }
        if !allowed() {
            return Err(ReaderTextError::Protected);
        }
        Ok(role)
    }

    /// Independent bounded native title query. Missing and unsupported
    /// attributes remain distinct, and oversized strings are not truncated.
    pub fn fixture_scalar_name(
        &self,
        pid: i32,
        generation: u64,
        allowed: impl Fn() -> bool,
    ) -> std::result::Result<String, ReaderTextError> {
        use ReaderTextError::*;
        let focus = self.fixture_scalar_target(pid, generation, &allowed)?;
        let role = fixture_ordinary_role(&focus)?;
        if !allowed() {
            return Err(Protected);
        }
        let raw = checked_attribute(&focus, "AXTitle")?;
        if !allowed() {
            return Err(Protected);
        }
        let name = fixture_bounded_string(&raw, 128)?;
        drop(raw);
        let after = self.fixture_scalar_target(pid, generation, &allowed)?;
        if !same(Some(&focus), Some(&after)) || fixture_ordinary_role(&after)? != role {
            return Err(Stale);
        }
        if !allowed() {
            return Err(Protected);
        }
        Ok(name)
    }

    fn fixture_scalar_target(
        &self,
        pid: i32,
        generation: u64,
        allowed: &dyn Fn() -> bool,
    ) -> std::result::Result<AXElement, ReaderTextError> {
        use ReaderTextError::*;
        if !allowed() {
            return Err(Protected);
        }
        let focus = self.fixture_focus(pid, generation).ok_or(Stale)?;
        if self.previous_birth.is_none() {
            return Err(Stale);
        }
        if !allowed() {
            return Err(Protected);
        }
        Ok(focus)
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

    /// Explicitly scoped to the controlled text pilot. Legacy consumers
    /// receive None on failure; native qualification retains the reason.
    pub fn read_text(&self, generation: u64, max_units: usize) -> Option<ReaderText> {
        self.read_text_checked(generation, max_units).ok()
    }

    pub fn read_text_guarded(
        &self,
        generation: u64,
        max_units: usize,
        allowed: impl Fn() -> bool,
    ) -> Option<ReaderText> {
        self.read_text_guarded_checked(generation, max_units, &allowed)
            .ok()
    }

    pub fn read_text_checked(
        &self,
        generation: u64,
        max_units: usize,
    ) -> std::result::Result<ReaderText, ReaderTextError> {
        self.read_text_guarded_checked(generation, max_units, &|| true)
    }

    fn read_text_guarded_checked(
        &self,
        generation: u64,
        max_units: usize,
        allowed: &dyn Fn() -> bool,
    ) -> std::result::Result<ReaderText, ReaderTextError> {
        use ReaderTextError::*;
        if !allowed() {
            return Err(Protected);
        }
        if !reader_accessibility_trusted() {
            return Err(PermissionDenied);
        }
        if generation == 0 || generation != self.focus_generation {
            return Err(Stale);
        }
        let old = self.previous_focus.as_ref().ok_or(Stale)?;
        let (pid, app) = self.focused_application().ok_or(Stale)?;
        if pid != self.previous_pid || launch_identity(pid) != self.previous_birth {
            return Err(Stale);
        }
        if !crate::reader_application_matches(
            pid,
            &["com.apple.TextEdit", "org.allaloud.validation"],
        ) {
            return Err(Unsupported);
        }
        let focus = object_attr(&app, "AXFocusedUIElement").ok_or(Unavailable)?;
        if !same(Some(old), Some(&focus)) {
            return Err(Stale);
        }
        known_text_area_guarded(&focus, allowed)?;
        if !allowed() {
            return Err(Protected);
        }
        let count = checked_count(&focus)?;
        // This check must precede AXValue and AXStringForRange.
        if count > max_units.min(16_384) {
            return Err(Oversize);
        }
        if !allowed() {
            return Err(Protected);
        }
        let before = checked_range(&focus)?;
        let end = usize::try_from(
            before
                .location
                .checked_add(before.length)
                .ok_or(Malformed)?,
        )
        .map_err(|_| Malformed)?;
        if end > count {
            return Err(Malformed);
        }
        if !allowed() {
            return Err(Protected);
        }
        let text = read_bounded_text(&focus, count, allowed)?;
        let line = if before.length == 0 {
            match visual_line_checked(
                &focus,
                usize::try_from(before.location).map_err(|_| Malformed)?,
                count,
                allowed,
            ) {
                Ok(line) => Some(line),
                Err(Protected | PermissionDenied) => return Err(Protected),
                Err(_) => None,
            }
        } else {
            None
        };
        if !allowed() {
            return Err(Protected);
        }
        let after = checked_range(&focus)?;
        if !allowed() {
            return Err(Protected);
        }
        if checked_count(&focus)? != count {
            return Err(Stale);
        }
        if !allowed() {
            return Err(Protected);
        }
        let (now_pid, now_app) = self.focused_application().ok_or(Stale)?;
        if now_pid != pid || launch_identity(pid) != self.previous_birth {
            return Err(Stale);
        }
        let now_focus = object_attr(&now_app, "AXFocusedUIElement").ok_or(Unavailable)?;
        if !reader_accessibility_trusted() {
            return Err(PermissionDenied);
        }
        if before != after || !same(Some(&focus), Some(&now_focus)) {
            return Err(Stale);
        }
        known_text_area_guarded(&now_focus, allowed).map_err(|error| {
            if error == Unsupported {
                Stale
            } else {
                error
            }
        })?;
        if !allowed() {
            return Err(Protected);
        }
        let now_window = object_attr(&now_app, "AXFocusedWindow");
        if !same(self.previous_window.as_ref(), now_window.as_ref())
            || self.focused_pid() != Some(pid)
        {
            return Err(Stale);
        }
        if !reader_accessibility_trusted() {
            return Err(PermissionDenied);
        }
        if !allowed() {
            return Err(Protected);
        }
        let start = usize::try_from(after.location).map_err(|_| Malformed)?;
        let length = usize::try_from(after.length).map_err(|_| Malformed)?;
        if start.checked_add(length).ok_or(Malformed)? > count {
            return Err(Malformed);
        }
        Ok(ReaderText {
            text,
            start,
            length,
            line,
        })
    }

    /// Attest only the immutable synthetic shared-credit fixture's native
    /// root, on the original native owner. The independently authored
    /// revision journal remains a separate caller obligation.
    pub fn fixture_credit_root_matches(
        &self,
        pid: i32,
        anchor: ReaderAnchor,
        allowed: impl Fn() -> bool,
    ) -> bool {
        self.fixture_credit_root_check(pid, anchor, allowed).is_ok()
    }

    /// Content-free stage classification for the isolated native fixture.
    /// Revalidate both focus and window identities through fixture_focus;
    /// never infer a new original anchor after a failed observation.
    pub fn fixture_credit_root_check(
        &self,
        pid: i32,
        anchor: ReaderAnchor,
        allowed: impl Fn() -> bool,
    ) -> std::result::Result<(), &'static str> {
        self.fixture_credit_root_resolve(pid, anchor, &allowed)
            .map(|_| ())
            .map_err(|(stage, _)| stage)
    }

    // The returned element is the independently revalidated ORIGINAL
    // focus/root. Reuse it within the same acquisition boundary instead
    // of performing another identical root lookup. No cross-page caching.
    fn fixture_credit_root_resolve(
        &self,
        pid: i32,
        anchor: ReaderAnchor,
        allowed: &dyn Fn() -> bool,
    ) -> std::result::Result<AXElement, (&'static str, ReaderTextError)> {
        use ReaderTextError::*;
        if !allowed() {
            return Err(("policy-before", Protected));
        }
        if self.previous_birth.is_none()
            || anchor.process_generation == 0
            || self.process_generation != anchor.process_generation
            || self.window_generation != anchor.window_generation
            || self.focus_generation != anchor.focus_generation
        {
            return Err(("original-anchor", Stale));
        }
        let window = self
            .previous_window
            .as_ref()
            .ok_or(("missing-window", Stale))?;
        let mut window_pid = 0;
        if unsafe { safe_ax_get_pid(window.as_ptr(), &mut window_pid) } != AX_ERROR_SUCCESS
            || window_pid != pid
        {
            return Err(("window-owner", Stale));
        }
        let focus = self
            .fixture_focus_checked(pid, anchor.focus_generation)
            .map_err(|(stage, error)| {
                eprintln!("DOC-P01 root pre-focus substage={stage} error={error:?}");
                ("focus-before", error)
            })?;
        if !allowed() {
            return Err(("policy-metadata", Protected));
        }
        match checked_attribute(&focus, "AXIdentifier")
            .and_then(|value| fixture_matches_literal(&value, "allaloud.doc.credit.root"))
        {
            Ok(true) => {}
            Ok(false) => return Err(("root-mismatch", Stale)),
            Err(error) => return Err(("root-unavailable", error)),
        }
        known_text_area_guarded(&focus, allowed).map_err(|error| ("ordinary-role", error))?;
        if !allowed() {
            return Err(("policy-after-metadata", Protected));
        }
        let after = self
            .fixture_focus_checked(pid, anchor.focus_generation)
            .map_err(|(stage, error)| {
                eprintln!("DOC-P01 root post-focus substage={stage} error={error:?}");
                ("focus-after", error)
            })?;
        if !same(Some(&focus), Some(&after))
            || self.focused_pid() != Some(pid)
            || launch_identity(pid) != self.previous_birth
        {
            return Err(("final-native-identity", Stale));
        }
        if !allowed() {
            return Err(("policy-final", Protected));
        }
        Ok(after)
    }

    /// DOC-P01 fixture capability probe. This is not a document revision or
    /// continuation authority. The fixture must independently hold its content
    /// stable. Do not use the extent as proof of unchanged content.
    pub fn fixture_text_extent(
        &self,
        pid: i32,
        generation: u64,
        allowed: impl Fn() -> bool,
    ) -> std::result::Result<usize, ReaderTextError> {
        use ReaderTextError::*;
        if !allowed() {
            return Err(Protected);
        }
        let focus = self.fixture_focus(pid, generation).ok_or(Stale)?;
        fixture_text_area_ordinary(&focus)?;
        let count = checked_count(&focus)?;
        if !allowed() {
            return Err(Protected);
        }
        let after = self.fixture_focus(pid, generation).ok_or(Stale)?;
        if !same(Some(&focus), Some(&after)) {
            return Err(Stale);
        }
        Ok(count)
    }

    /// A caller-bounded scalar-safe range acquisition, without AXValue fallback.
    /// Reject split surrogate ranges rather than truncating or altering text.
    /// The caller must hold the native allocation reservation before calling;
    /// this standalone fixture method does not implement shared credits.
    pub fn fixture_text_fragment(
        &self,
        pid: i32,
        generation: u64,
        extent: usize,
        start: usize,
        length: usize,
        allowed: impl Fn() -> bool,
    ) -> std::result::Result<String, ReaderTextError> {
        if length == 0 || length > 4096 {
            return Err(ReaderTextError::Oversize);
        }
        let mut units = vec![0u16; length];
        self.fixture_text_units((pid, generation, None), extent, start, &mut units, &allowed)?;
        let text = String::from_utf16(&units).map_err(|_| ReaderTextError::Malformed)?;
        if !allowed() {
            return Err(ReaderTextError::Protected);
        }
        Ok(text)
    }

    /// DOC-P01 native seam. Both destination and UTF-16 scratch must be
    /// reserved by the caller before acquisition. No heap-backed Rust
    /// intermediate or normalization. Native CFString allocation remains
    /// opaque and is NOT proven bounded by these caller-side slices.
    /// A failed result MUST be discarded, never admitted as a partial page.
    pub fn fixture_text_fragment_into(
        &self,
        pid: i32,
        generation: u64,
        extent: usize,
        range: std::ops::Range<usize>,
        buffers: (&mut [u16], &mut [u8]),
        allowed: impl Fn() -> bool,
    ) -> std::result::Result<usize, ReaderTextError> {
        self.fixture_text_fragment_into_scoped(
            (pid, generation, None),
            extent,
            range,
            buffers,
            &allowed,
        )
    }

    /// Credit-backed fixture seam: the pre/post native target checks also
    /// attest the original root identifier and ordinary role. No separate
    /// duplicate root acquisition is needed immediately before or after
    /// this call. The shared acceptance fence remains an independent step.
    pub fn fixture_credit_text_fragment_into(
        &self,
        pid: i32,
        anchor: ReaderAnchor,
        extent: usize,
        range: std::ops::Range<usize>,
        buffers: (&mut [u16], &mut [u8]),
        allowed: impl Fn() -> bool,
    ) -> std::result::Result<usize, ReaderTextError> {
        self.fixture_text_fragment_into_scoped(
            (pid, anchor.focus_generation, Some(anchor)),
            extent,
            range,
            buffers,
            &allowed,
        )
    }

    fn fixture_text_fragment_into_scoped(
        &self,
        target: (i32, u64, Option<ReaderAnchor>),
        extent: usize,
        range: std::ops::Range<usize>,
        buffers: (&mut [u16], &mut [u8]),
        allowed: &dyn Fn() -> bool,
    ) -> std::result::Result<usize, ReaderTextError> {
        use ReaderTextError::*;
        let (units, destination) = buffers;
        if range.end.checked_sub(range.start) != Some(units.len())
            || units.is_empty()
            || units.len() > 4096
            || units
                .len()
                .checked_mul(3)
                .is_none_or(|bytes| bytes > destination.len())
        {
            return Err(Oversize);
        }
        self.fixture_text_units(target, extent, range.start, units, allowed)?;
        let written = strict_utf16_into(units, destination)?;
        if !allowed() {
            return Err(Protected);
        }
        Ok(written)
    }

    fn fixture_text_units(
        &self,
        target: (i32, u64, Option<ReaderAnchor>),
        extent: usize,
        start: usize,
        units: &mut [u16],
        allowed: &dyn Fn() -> bool,
    ) -> std::result::Result<(), ReaderTextError> {
        use ReaderTextError::*;
        let (pid, generation, root) = target;
        let began = Instant::now();
        let report = |stage: &'static str, error| {
            eprintln!(
                "DOC-P01 native units stage={stage} elapsed_us={} error={error:?}",
                began.elapsed().as_micros()
            );
            error
        };
        let length = units.len();
        if length == 0 || length > 4096 || start.checked_add(length).is_none_or(|end| end > extent)
        {
            return Err(Oversize);
        }
        if !allowed() {
            return Err(Protected);
        }
        let resolve = |phase: &'static str| {
            let result = match root {
                Some(anchor) => self.fixture_credit_root_resolve(pid, anchor, allowed),
                None => self.fixture_focus_checked(pid, generation),
            };
            result.map_err(|(stage, error)| {
                eprintln!("DOC-P01 native units {phase} substage={stage}");
                report(phase, error)
            })
        };
        let focus = resolve("pre-focus")?;
        if root.is_none() {
            fixture_text_area_ordinary(&focus).map_err(|error| report("role", error))?;
        }
        if root.is_some() && !allowed() {
            return Err(Protected);
        }
        if checked_count(&focus).map_err(|error| report("pre-count", error))? != extent {
            return Err(report("pre-extent", Stale));
        }
        if !allowed() {
            return Err(Protected);
        }
        let offset = isize::try_from(start).map_err(|_| Malformed)?;
        let count = isize::try_from(length).map_err(|_| Malformed)?;
        let range = AXElement::from_owned(unsafe { safe_ax_value_create_cf_range(offset, count) });
        if range.is_null() {
            return Err(Unavailable);
        }
        let value =
            parameterized(&focus, "AXStringForRange", range.as_ptr()).map_err(|status| {
                eprintln!("DOC-P01 native range status={status}");
                report("parameterized", text_error(status))
            })?;
        if !allowed() {
            return Err(Protected);
        }
        if !unsafe { safe_reader_copy_utf16(value.as_ptr(), count, units.as_mut_ptr()) } {
            return Err(Malformed);
        }
        // The exact native payload has been copied into the caller's
        // reserved scratch. Release both owned CF objects before further
        // identity/extent IPC. RAII also releases them on all error paths.
        // Internal AX/CF transport allocation sizes remain opaque.
        drop(value);
        drop(range);
        let current = resolve("post-focus")?;
        if !same(Some(&focus), Some(&current)) {
            return Err(report("post-focus-identity", Stale));
        }
        if root.is_some() && !allowed() {
            return Err(Protected);
        }
        if checked_count(&current).map_err(|error| report("post-count", error))? != extent {
            return Err(report("post-extent", Stale));
        }
        if !allowed() {
            return Err(Protected);
        }
        Ok(())
    }

    /// Probe a window's immediate children in bounded batches. Retain only
    /// one native array; no complete recursive tree or provider token registry.
    /// Count is a measurement, not evidence of stable revision or completeness.
    pub fn fixture_child_page(
        &self,
        pid: i32,
        generation: u64,
        offset: usize,
        limit: usize,
        allowed: impl Fn() -> bool,
    ) -> std::result::Result<(usize, usize), ReaderTextError> {
        use ReaderTextError::*;
        if limit == 0 || limit > 64 {
            return Err(Oversize);
        }
        if !allowed() {
            return Err(Protected);
        }
        let _focus = self.fixture_focus(pid, generation).ok_or(Stale)?;
        let window = self.previous_window.as_ref().ok_or(Stale)?;
        let mut count = 0;
        let status = unsafe { safe_reader_child_count(window.as_ptr(), &mut count) };
        if status != AX_ERROR_SUCCESS {
            return Err(text_error(status));
        }
        let total = usize::try_from(count).map_err(|_| Malformed)?;
        if offset > total {
            return Err(Stale);
        }
        let requested = limit.min(total - offset);
        if !allowed() {
            return Err(Protected);
        }
        if requested > 0 {
            let mut array = std::ptr::null();
            let status = unsafe {
                safe_reader_child_page(
                    window.as_ptr(),
                    isize::try_from(offset).map_err(|_| Malformed)?,
                    isize::try_from(requested).map_err(|_| Malformed)?,
                    &mut array,
                )
            };
            let owned = AXElement::from_owned(array as CFTypeRef);
            if status != AX_ERROR_SUCCESS {
                return Err(text_error(status));
            }
            if owned.is_null()
                || unsafe { safe_cf_get_type_id(array) != safe_cf_array_get_type_id() }
                || usize::try_from(unsafe { safe_cf_array_get_count(array) }).ok()
                    != Some(requested)
            {
                return Err(Malformed);
            }
            for i in 0..requested {
                let child = unsafe {
                    safe_cf_array_get_value(array, isize::try_from(i).map_err(|_| Malformed)?)
                };
                let mut owner = 0;
                if !unsafe { safe_reader_is_element(child) }
                    || unsafe { safe_ax_get_pid(child, &mut owner) } != AX_ERROR_SUCCESS
                    || owner != pid
                {
                    return Err(Malformed);
                }
            }
        }
        let mut after = 0;
        if unsafe { safe_reader_child_count(window.as_ptr(), &mut after) } != AX_ERROR_SUCCESS
            || after != count
            || self.fixture_focus(pid, generation).is_none()
        {
            return Err(Stale);
        }
        if !allowed() {
            return Err(Protected);
        }
        Ok((total, requested))
    }

    fn fixture_rich_root(
        &self,
        receipt: &ReaderObservationReceipt,
        allowed: &dyn Fn() -> bool,
    ) -> std::result::Result<(AXElement, usize), ReaderTextError> {
        use ReaderTextError::*;
        let pid = receipt.structure().application_pid;
        let guard = || allowed() && self.observation_unrevoked(receipt);
        if !guard() || !crate::reader_application_matches(pid, &["org.allaloud.validation"]) {
            return Err(Stale);
        }
        let window = self.previous_window.as_ref().ok_or(Stale)?;
        let (count, nodes) = fixture_fixed_children::<16>(window, pid, 0, 16, &guard)?;
        if count > 16 {
            return Err(Oversize);
        }
        let mut root = None;
        for node in nodes.into_iter().flatten() {
            if !guard() {
                return Err(Protected);
            }
            match fixture_identifier_matches(&node, format_args!("allaloud.doc.linked-rich")) {
                Ok(true) if root.is_none() => root = Some(node),
                Ok(true) => return Err(Malformed),
                Ok(false) | Err(Missing | Unsupported) => {}
                Err(error) => return Err(error),
            }
        }
        let root = root.ok_or(Unsupported)?;
        fixture_rich_role(&root, "AXDocument", &guard)?;
        if !guard() {
            return Err(Protected);
        }
        let parent = checked_attribute(&root, "AXParent")?;
        if !unsafe { safe_reader_is_element(parent.as_ptr()) } || !same(Some(window), Some(&parent))
        {
            return Err(Stale);
        }
        drop(parent);
        for attribute in ["AXTitle", "AXDescription", "AXValue"] {
            fixture_rich_absent(&root, attribute, &guard)?;
        }
        if !guard() {
            return Err(Protected);
        }
        let mut count = 0isize;
        let status = unsafe { safe_reader_child_count(root.as_ptr(), &mut count) };
        if status != AX_ERROR_SUCCESS {
            return Err(text_error(status));
        }
        let extent = usize::try_from(count).map_err(|_| Malformed)?;
        if extent != 3 || !guard() {
            return Err(Stale);
        }
        Ok((root, extent))
    }

    pub fn fixture_bind_rich_root<'a>(
        &'a self,
        receipt: &'a ReaderObservationReceipt,
        allowed: impl Fn() -> bool,
    ) -> std::result::Result<FixtureRichRoot<'a>, ReaderTextError> {
        let result = (|| {
            if !self.revalidate_observation(receipt, &allowed) {
                return Err(ReaderTextError::Stale);
            }
            let (root, extent) = self.fixture_rich_root(receipt, &allowed)?;
            if !self.revalidate_observation(receipt, &allowed) {
                return Err(ReaderTextError::Stale);
            }
            Ok(FixtureRichRoot {
                reader: self,
                receipt,
                root,
                extent,
            })
        })();
        if result.is_err() {
            self.retire_observation(receipt);
        }
        result
    }

    /// Isolated native demand seam for the independently witnessed synthetic
    /// structure fixture. The requested original ordinal is used directly;
    /// never walk preceding siblings or build an index. Caller owns the
    /// destination and must independently reserve native backing/scratch
    /// before the call. The receipt and revision predicate are separate:
    /// neither child count nor notification silence grants a revision.
    /// No shared directory/continuation implementation or production grant.
    pub fn fixture_structure_window_into(
        &self,
        receipt: &ReaderObservationReceipt,
        group_index: usize,
        offset: usize,
        destination: &mut [usize],
        allowed: impl Fn() -> bool,
    ) -> std::result::Result<(usize, usize), ReaderTextError> {
        use ReaderTextError::*;
        let extent = [10000usize, 25000, 100001]
            .get(group_index)
            .copied()
            .ok_or(Unsupported)?;
        if destination.is_empty() || destination.len() > 64 || offset > extent {
            return Err(Oversize);
        }
        let result = self.acquire_fixture_structure_window(
            receipt,
            group_index,
            extent,
            offset,
            destination,
            &allowed,
        );
        if result.is_err() {
            // Original observed acquisition failure is terminal for this
            // receipt. No partial output, retry or successor revocation.
            self.observations.revoke_if_original(&receipt.stamp);
        }
        result
    }

    fn acquire_fixture_structure_window(
        &self,
        receipt: &ReaderObservationReceipt,
        group_index: usize,
        extent: usize,
        offset: usize,
        destination: &mut [usize],
        allowed: &dyn Fn() -> bool,
    ) -> std::result::Result<(usize, usize), ReaderTextError> {
        use ReaderTextError::*;
        let guard = || allowed() && self.observation_unrevoked(receipt);
        if !guard() || !self.revalidate_observation(receipt, guard) {
            return Err(Stale);
        }
        let pid = receipt.structure().application_pid;
        if !crate::reader_application_matches(pid, &["org.allaloud.validation"]) {
            return Err(Stale);
        }
        let window = self.previous_window.as_ref().ok_or(Stale)?;
        let (window_count, roots) = fixture_fixed_children::<16>(window, pid, 0, 16, &guard)?;
        // Never silently truncate the bounded root resolution.
        if window_count > 16 {
            return Err(Oversize);
        }
        let mut root = None;
        for candidate in roots.into_iter().flatten() {
            if !guard() {
                return Err(Protected);
            }
            match fixture_identifier_matches(&candidate, format_args!("allaloud.doc.structure")) {
                Ok(true) => {
                    if root.is_some() {
                        return Err(Malformed);
                    }
                    root = Some(candidate);
                }
                Ok(false) | Err(Missing | Unsupported) => {}
                Err(error) => return Err(error),
            }
        }
        let root = root.ok_or(Unsupported)?;
        if !guard() {
            return Err(Protected);
        }
        let parent = checked_attribute(&root, "AXParent")?;
        if !unsafe { safe_reader_is_element(parent.as_ptr()) } || !same(Some(window), Some(&parent))
        {
            return Err(Stale);
        }
        drop(parent);
        let (group_count, groups) =
            fixture_fixed_children::<1>(&root, pid, group_index, 1, &guard)?;
        if group_count != 4 {
            return Err(Malformed);
        }
        let group = groups.into_iter().flatten().next().ok_or(Malformed)?;
        if !guard() {
            return Err(Protected);
        }
        if !fixture_identifier_matches(&group, format_args!("wide-{extent}"))? {
            return Err(Stale);
        }
        if !guard() {
            return Err(Protected);
        }
        let parent = checked_attribute(&group, "AXParent")?;
        if !unsafe { safe_reader_is_element(parent.as_ptr()) } || !same(Some(&root), Some(&parent))
        {
            return Err(Stale);
        }
        drop(parent);
        let (total, children) =
            fixture_fixed_children::<64>(&group, pid, offset, destination.len(), &guard)?;
        let count = destination.len().min(extent - offset);
        if total != extent || children.iter().flatten().count() != count {
            return Err(Stale);
        }
        // Validate the complete requested slice before touching caller
        // output. Only exact provider-observed fixture identity/order is
        // projected; native handles are dropped before final admission.
        let mut verified = [0usize; 64];
        for (index, child) in children.iter().flatten().enumerate() {
            if !guard() {
                return Err(Protected);
            }
            let ordinal = offset.checked_add(index).ok_or(Oversize)?;
            if !fixture_identifier_matches(child, format_args!("leaf-{extent}-{ordinal}"))? {
                return Err(Stale);
            }
            if !guard() {
                return Err(Protected);
            }
            let role = checked_attribute(child, "AXRole")?;
            if !fixture_matches_literal(&role, "AXStaticText")? {
                return Err(Malformed);
            }
            drop(role);
            if !guard() {
                return Err(Protected);
            }
            let parent = checked_attribute(child, "AXParent")?;
            if !unsafe { safe_reader_is_element(parent.as_ptr()) }
                || !same(Some(&group), Some(&parent))
            {
                return Err(Stale);
            }
            *verified.get_mut(index).ok_or(Oversize)? = ordinal;
        }
        drop(children);
        drop(group);
        drop(root);
        if !guard() || !self.revalidate_observation(receipt, guard) {
            return Err(Stale);
        }
        destination
            .get_mut(..count)
            .ok_or(Oversize)?
            .copy_from_slice(verified.get(..count).ok_or(Oversize)?);
        Ok((total, count))
    }

    /// Fixture-only bounded structural sampling. Resolves the original
    /// window/focus and exact synthetic root, then visits indexed child
    /// ranges and a single depth path. Full mode validates every wide child.
    /// Never issues document authority.
    pub fn fixture_structure_probe(
        &self,
        pid: i32,
        generation: u64,
        full: bool,
        allowed: impl Fn() -> bool,
        mut report: impl FnMut(usize, usize, usize, u128, u128),
    ) -> std::result::Result<usize, ReaderTextError> {
        use ReaderTextError::*;
        if !allowed() {
            return Err(Protected);
        }
        let _focus = self.fixture_focus(pid, generation).ok_or(Stale)?;
        if self.previous_birth.is_none() {
            return Err(Stale);
        }
        let window = self.previous_window.as_ref().ok_or(Stale)?;
        // Deny a real nonempty child result after the native range call,
        // before any child handles can be retained by the Rust consumer.
        let policy_checks = std::cell::Cell::new(0usize);
        let cancelled = fixture_children_slice(window, pid, 0, 1, &|| {
            let next = policy_checks.get() + 1;
            policy_checks.set(next);
            next < 3 && allowed()
        });
        if !matches!(cancelled, Err(Protected)) || policy_checks.get() != 3 {
            return Err(Malformed);
        }
        // Confirm the denied batch did not consume or invalidate the original
        // native authority. Only the synthetic permission predicate changed.
        if self.fixture_focus(pid, generation).is_none() {
            return Err(Stale);
        }
        let roots = fixture_children_slice(window, pid, 0, 16, &allowed)?;
        let root = roots
            .1
            .into_iter()
            .find(|node| fixture_identifier(node).as_deref() == Ok("allaloud.doc.structure"))
            .ok_or(Unsupported)?;
        let (count, groups) = fixture_children_slice(&root, pid, 0, 4, &allowed)?;
        if count != 4 || groups.len() != 4 {
            return Err(Malformed);
        }
        let mut groups = groups.into_iter();
        for expected in [10000usize, 25000, 100001] {
            let group = groups.next().ok_or(Malformed)?;
            if fixture_identifier(&group)? != format!("wide-{expected}") {
                return Err(Malformed);
            }
            let began = Instant::now();
            let mut sampled = 0usize;
            let mut pages = 0usize;
            let mut max_page_us = 0u128;
            // Explicit fixture schedule; no retained index or visited-node set.
            // Full mode walks every original numeric offset exactly once.
            let page_count = if full { expected.div_ceil(64) } else { 3 };
            for page in 0..page_count {
                if !allowed() {
                    return Err(Protected);
                }
                if self.fixture_focus(pid, generation).is_none() {
                    return Err(Stale);
                }
                let offset = if full {
                    page.checked_mul(64).ok_or(Oversize)?
                } else {
                    match page {
                        0 => 0,
                        1 => expected / 2,
                        _ => expected - 64,
                    }
                };
                let requested = (expected - offset).min(64);
                let page_start = Instant::now();
                let (total, children) =
                    fixture_children_slice(&group, pid, offset, requested, &allowed)?;
                if total != expected || children.len() != requested {
                    return Err(Malformed);
                }
                for (index, child) in children.iter().enumerate() {
                    if !allowed() {
                        return Err(Protected);
                    }
                    if fixture_identifier(child)? != format!("leaf-{expected}-{}", offset + index) {
                        return Err(Malformed);
                    }
                    let parent = object_attr(child, "AXParent").ok_or(Unsupported)?;
                    if !same(Some(&group), Some(&parent)) {
                        return Err(Stale);
                    }
                    sampled += 1;
                }
                if self.fixture_focus(pid, generation).is_none() {
                    return Err(Stale);
                }
                drop(children);
                pages += 1;
                max_page_us = max_page_us.max(page_start.elapsed().as_micros());
            }
            if !allowed() {
                return Err(Protected);
            }
            if full && sampled != expected {
                return Err(Malformed);
            }
            // Confirm the terminal empty slice at the original extent.
            let (terminal_count, terminal) =
                fixture_children_slice(&group, pid, expected, 1, &allowed)?;
            if terminal_count != expected || !terminal.is_empty() {
                return Err(Stale);
            }
            report(
                expected,
                sampled,
                pages,
                began.elapsed().as_micros(),
                max_page_us,
            );
        }
        let mut node = groups.next().ok_or(Malformed)?;
        let mut depth = 0usize;
        loop {
            if !allowed() {
                return Err(Protected);
            }
            if fixture_identifier(&node)? != format!("deep-{depth}") {
                return Err(Malformed);
            }
            let (total, mut children) = fixture_children_slice(&node, pid, 0, 1, &allowed)?;
            if depth == 160 {
                if total != 0 || !children.is_empty() {
                    return Err(Malformed);
                }
                break;
            }
            if total != 1 {
                return Err(Malformed);
            }
            let child = children.pop().ok_or(Malformed)?;
            let parent = object_attr(&child, "AXParent").ok_or(Unsupported)?;
            if !same(Some(&node), Some(&parent)) {
                return Err(Stale);
            }
            node = child;
            depth += 1;
            if self.fixture_focus(pid, generation).is_none() {
                return Err(Stale);
            }
        }
        if !allowed() {
            return Err(Protected);
        }
        Ok(depth)
    }

    /// Qualification only: read a bounded native line in the independently
    /// authored large synthetic document, without fetching its full AXValue.
    /// This is not a shared TextContext or a production document cursor.
    pub fn probe_fixture_large_line(
        &self,
        pid: i32,
        generation: u64,
    ) -> std::result::Result<bool, ReaderTextError> {
        use ReaderTextError::*;
        let focus = self.fixture_focus(pid, generation).ok_or(Stale)?;
        if ax_string(focus.as_ptr(), "AXRole").as_deref() != Some("AXTextArea")
            || ax_string(focus.as_ptr(), "AXSubrole").as_deref() == Some("AXSecureTextField")
        {
            return Err(Unsupported);
        }
        let count = checked_count(&focus)?;
        if count <= 16_384 {
            return Err(Stale);
        }
        let caret = checked_range(&focus)?;
        if caret.length != 0 {
            return Err(Stale);
        }
        let caret_index = usize::try_from(caret.location).map_err(|_| Malformed)?;
        let (start, length) = visual_line_checked(&focus, caret_index, count, &|| true)?;
        if length == 0 || length > 1024 {
            return Err(Oversize);
        }
        let range = AXElement::from_owned(unsafe {
            safe_ax_value_create_cf_range(
                isize::try_from(start).map_err(|_| Malformed)?,
                isize::try_from(length).map_err(|_| Malformed)?,
            )
        });
        if range.is_null() {
            return Err(Unavailable);
        }
        let value =
            parameterized(&focus, "AXStringForRange", range.as_ptr()).map_err(text_error)?;
        let fragment = bounded_string(&value, length).ok_or(Malformed)?;
        let current = self.fixture_focus(pid, generation).ok_or(Stale)?;
        if !same(Some(&focus), Some(&current))
            || checked_range(&current)? != caret
            || checked_count(&current)? != count
        {
            return Err(Stale);
        }
        Ok(fragment.trim_end_matches(['\r', '\n']) == "AllAloud bounded large document line.")
    }
}

impl Drop for ReaderSession {
    fn drop(&mut self) {
        // Terminal retirement: invalidate the original wake source and
        // receipt, remove local observer source, then release native handles
        // on their owner. Do not issue new per-notification provider IPC
        // during shutdown. The OS owns cleanup of a released AXObserver;
        // this does not assert a remotely confirmed removal or bound the
        // duration of opaque CF/AX destruction.
        self.retire_local_observation();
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

// Validate the complete native range before writing any UTF-8. Exact
// original scalar sequence is retained; neither lossy replacement nor a
// silently clipped logical fragment is permitted.
fn strict_utf16_into(
    units: &[u16],
    destination: &mut [u8],
) -> std::result::Result<usize, ReaderTextError> {
    use ReaderTextError::*;
    let needed = char::decode_utf16(units.iter().copied()).try_fold(0usize, |n, scalar| {
        n.checked_add(scalar.map_err(|_| Malformed)?.len_utf8())
            .ok_or(Oversize)
    })?;
    if needed > destination.len() {
        return Err(Oversize);
    }
    let mut written = 0usize;
    for scalar in char::decode_utf16(units.iter().copied()) {
        let scalar = scalar.map_err(|_| Malformed)?;
        let end = written.checked_add(scalar.len_utf8()).ok_or(Oversize)?;
        let target = destination.get_mut(written..end).ok_or(Oversize)?;
        scalar.encode_utf8(target);
        written = end;
    }
    Ok(written)
}

// Exact bounded native scalar comparison with no Rust heap-backed string.
// Never interpret a failed native metadata read as an ordinary value.
fn fixture_matches_literal(
    value: &AXElement,
    expected: &str,
) -> std::result::Result<bool, ReaderTextError> {
    use ReaderTextError::*;
    let count = usize::try_from(unsafe { safe_reader_string_length(value.as_ptr()) })
        .map_err(|_| Malformed)?;
    let mut units = [0u16; 128];
    let range = units.get_mut(..count).ok_or(Oversize)?;
    if !unsafe { safe_reader_copy_utf16(value.as_ptr(), count as isize, range.as_mut_ptr()) } {
        return Err(Malformed);
    }
    // Validate native scalar boundaries even for a nonmatching string.
    if char::decode_utf16(range.iter().copied()).any(|unit| unit.is_err()) {
        return Err(Malformed);
    }
    Ok(range.iter().copied().eq(expected.encode_utf16()))
}

// Used exclusively after fixture_focus has verified the consented synthetic
// application. Explicit native Missing/Unsupported subrole is permitted for
// this known TextArea fixture. Transient failures, malformed metadata, and
// secure subroles never authorize a range read. Not a generic app policy.
fn fixture_text_area_ordinary(focus: &AXElement) -> std::result::Result<(), ReaderTextError> {
    use ReaderTextError::*;
    let role = checked_attribute(focus, "AXRole")?;
    if !fixture_matches_literal(&role, "AXTextArea")? {
        return Err(Unsupported);
    }
    drop(role);
    match checked_attribute(focus, "AXSubrole") {
        Ok(value) if fixture_matches_literal(&value, "AXSecureTextField")? => Err(Protected),
        Ok(_) | Err(Missing | Unsupported) => Ok(()),
        Err(error) => Err(error),
    }
}

// Guarded variant for the explicitly allowlisted text pilot and shared
// synthetic credit fixture. Check original policy around native metadata;
// missing/unsupported subrole is not a generic positive sensitivity grant.
fn known_text_area_guarded(
    focus: &AXElement,
    allowed: &dyn Fn() -> bool,
) -> std::result::Result<(), ReaderTextError> {
    use ReaderTextError::*;
    if !allowed() {
        return Err(Protected);
    }
    let role = checked_attribute(focus, "AXRole")?;
    if !allowed() {
        return Err(Protected);
    }
    if fixture_matches_literal(&role, "AXSecureTextField")? {
        return Err(Protected);
    }
    if !fixture_matches_literal(&role, "AXTextArea")? {
        return Err(Unsupported);
    }
    drop(role);
    if !allowed() {
        return Err(Protected);
    }
    let subrole = checked_attribute(focus, "AXSubrole");
    if !allowed() {
        return Err(Protected);
    }
    match subrole {
        Ok(value) if fixture_matches_literal(&value, "AXSecureTextField")? => Err(Protected),
        Ok(_) | Err(Missing | Unsupported) => Ok(()),
        Err(error) => Err(error),
    }
}

fn fixture_bounded_string(
    value: &AXElement,
    limit: usize,
) -> std::result::Result<String, ReaderTextError> {
    use ReaderTextError::*;
    let count = usize::try_from(unsafe { safe_reader_string_length(value.as_ptr()) })
        .map_err(|_| Malformed)?;
    if count > limit || count > 128 {
        return Err(Oversize);
    }
    let mut units = [0u16; 128];
    if !unsafe { safe_reader_copy_utf16(value.as_ptr(), count as isize, units.as_mut_ptr()) } {
        return Err(Malformed);
    }
    String::from_utf16(units.get(..count).ok_or(Malformed)?).map_err(|_| Malformed)
}

fn fixture_ordinary_role(focus: &AXElement) -> std::result::Result<Role, ReaderTextError> {
    use ReaderTextError::*;
    let raw = checked_attribute(focus, "AXRole")?;
    match fixture_bounded_string(&raw, 64)?.as_str() {
        "AXButton" => Ok(Role::Button),
        "AXCheckBox" => Ok(Role::CheckBox),
        _ => Err(Unsupported),
    }
}

// Synthetic fixture IDs only; never copy an unbounded attribute into Rust.
fn fixture_identifier(node: &AXElement) -> std::result::Result<String, ReaderTextError> {
    let value = checked_attribute(node, "AXIdentifier")?;
    fixture_bounded_string(&value, 128)
}

// Fixed stack formatting of synthetic numeric fixture identifiers. The
// provider still owns the actual identifier and its CF allocation.
fn fixture_identifier_matches(
    node: &AXElement,
    expected: std::fmt::Arguments<'_>,
) -> std::result::Result<bool, ReaderTextError> {
    use std::io::Write;
    use ReaderTextError::*;
    let mut bytes = [0u8; 64];
    let mut writer = bytes.as_mut_slice();
    writer.write_fmt(expected).map_err(|_| Oversize)?;
    let length = 64 - writer.len();
    let expected =
        std::str::from_utf8(bytes.get(..length).ok_or(Oversize)?).map_err(|_| Malformed)?;
    let value = checked_attribute(node, "AXIdentifier")?;
    fixture_matches_literal(&value, expected)
}

// One native child-slice implementation. The existing accepted standalone
// fixture retains its bounded Vec; the new demand path uses fixed slots.
fn fixture_children_slice(
    node: &AXElement,
    pid: i32,
    offset: usize,
    limit: usize,
    allowed: &dyn Fn() -> bool,
) -> std::result::Result<(usize, Vec<AXElement>), ReaderTextError> {
    let mut result = Vec::new();
    let total =
        fixture_visit_children(node, pid, offset, limit, allowed, |index, count, child| {
            if index == 0 {
                result = Vec::with_capacity(count);
            }
            result.push(child);
            Ok(())
        })?;
    Ok((total, result))
}

fn fixture_fixed_children<const N: usize>(
    node: &AXElement,
    pid: i32,
    offset: usize,
    limit: usize,
    allowed: &dyn Fn() -> bool,
) -> std::result::Result<(usize, [Option<AXElement>; N]), ReaderTextError> {
    use ReaderTextError::*;
    if N == 0 || N > 64 || limit > N {
        return Err(Oversize);
    }
    let mut slots = std::array::from_fn(|_| None);
    let total = fixture_visit_children(node, pid, offset, limit, allowed, |index, _, child| {
        *slots.get_mut(index).ok_or(Oversize)? = Some(child);
        Ok(())
    })?;
    Ok((total, slots))
}

fn fixture_visit_children(
    node: &AXElement,
    pid: i32,
    offset: usize,
    limit: usize,
    allowed: &dyn Fn() -> bool,
    mut visit: impl FnMut(usize, usize, AXElement) -> std::result::Result<(), ReaderTextError>,
) -> std::result::Result<usize, ReaderTextError> {
    use ReaderTextError::*;
    if limit == 0 || limit > 64 {
        return Err(Oversize);
    }
    if !allowed() {
        return Err(Protected);
    }
    let mut count = 0;
    let status = unsafe { safe_reader_child_count(node.as_ptr(), &mut count) };
    if status != AX_ERROR_SUCCESS {
        return Err(text_error(status));
    }
    let total = usize::try_from(count).map_err(|_| Malformed)?;
    if offset > total {
        return Err(Stale);
    }
    let requested = limit.min(total - offset);
    if !allowed() {
        return Err(Protected);
    }
    if requested > 0 {
        let mut array = std::ptr::null();
        let status = unsafe {
            safe_reader_child_page(
                node.as_ptr(),
                isize::try_from(offset).map_err(|_| Malformed)?,
                isize::try_from(requested).map_err(|_| Malformed)?,
                &mut array,
            )
        };
        let owned = AXElement::from_owned(array as CFTypeRef);
        if status != AX_ERROR_SUCCESS {
            return Err(text_error(status));
        }
        if !allowed() {
            return Err(Protected);
        }
        if owned.is_null()
            || unsafe { safe_cf_get_type_id(array) != safe_cf_array_get_type_id() }
            || usize::try_from(unsafe { safe_cf_array_get_count(array) }).ok() != Some(requested)
        {
            return Err(Malformed);
        }
        for i in 0..requested {
            if !allowed() {
                return Err(Protected);
            }
            let child = unsafe {
                safe_cf_array_get_value(array, isize::try_from(i).map_err(|_| Malformed)?)
            };
            let mut owner = 0;
            if !unsafe { safe_reader_is_element(child) }
                || unsafe { safe_ax_get_pid(child, &mut owner) } != AX_ERROR_SUCCESS
                || owner != pid
            {
                return Err(Malformed);
            }
            visit(i, requested, AXElement::from_borrowed(child))?;
        }
    }
    let mut after = 0;
    if unsafe { safe_reader_child_count(node.as_ptr(), &mut after) } != AX_ERROR_SUCCESS
        || after != count
    {
        return Err(Stale);
    }
    if !allowed() {
        return Err(Protected);
    }
    Ok(total)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopped_text_pilot_rejects_before_any_native_content_call() {
        let invalid = AXElement::from_owned(std::ptr::null());
        assert_eq!(
            read_bounded_text(&invalid, 0, &|| false),
            Err(ReaderTextError::Protected)
        );
        assert_eq!(
            read_bounded_text(&invalid, 4, &|| false),
            Err(ReaderTextError::Protected)
        );
        assert_eq!(
            visual_line_checked(&invalid, 0, 4, &|| false),
            Err(ReaderTextError::Protected)
        );
        assert_eq!(
            known_text_area_guarded(&invalid, &|| false),
            Err(ReaderTextError::Protected)
        );
    }

    #[test]
    fn command_source_wakes_owner_for_pre_wait_signal_and_retires_old_waker(
    ) -> std::result::Result<(), &'static str> {
        use core_foundation::runloop::CFRunLoopRunResult;
        use std::sync::atomic::Ordering;
        let owner = ReaderCommandWake::new().map_err(|_| "native wake source creation")?;
        let shared = owner.shared.clone();
        assert!(unsafe { safe_reader_source_attached(shared.source) });
        let old_waker = owner.waker();
        let worker_waker = old_waker.clone();
        std::thread::spawn(move || worker_waker.wake())
            .join()
            .map_err(|_| "wake thread")?;
        assert_eq!(owner.signal_count(), 1);
        // Signal happened before the owner entered the native wait.
        assert!(matches!(
            CFRunLoop::run_in_mode(
                unsafe { kCFRunLoopDefaultMode },
                Duration::from_millis(500),
                true
            ),
            CFRunLoopRunResult::HandledSource
        ));
        drop(owner);
        assert!(!shared.live.load(Ordering::Acquire));
        assert!(!unsafe { safe_reader_source_attached(shared.source) });
        let count = shared.signals.load(Ordering::Relaxed);
        let replacement = ReaderCommandWake::new().map_err(|_| "replacement source")?;
        old_waker.wake_by_ref();
        assert_eq!(shared.signals.load(Ordering::Relaxed), count);
        assert_eq!(replacement.signal_count(), 0);
        replacement.waker().wake();
        assert!(matches!(
            CFRunLoop::run_in_mode(
                unsafe { kCFRunLoopDefaultMode },
                Duration::from_millis(500),
                true
            ),
            CFRunLoopRunResult::HandledSource
        ));
        Ok(())
    }

    #[test]
    fn fixed_child_storage_rejects_out_of_capacity_before_native_acquisition() {
        let invalid = AXElement::from_owned(std::ptr::null());
        let checks = std::cell::Cell::new(0);
        let allowed = || {
            checks.set(checks.get() + 1);
            true
        };
        assert!(matches!(
            fixture_fixed_children::<0>(&invalid, 1, 0, 1, &allowed),
            Err(ReaderTextError::Oversize)
        ));
        assert!(matches!(
            fixture_fixed_children::<65>(&invalid, 1, 0, 1, &allowed),
            Err(ReaderTextError::Oversize)
        ));
        assert!(matches!(
            fixture_fixed_children::<8>(&invalid, 1, 0, 9, &allowed),
            Err(ReaderTextError::Oversize)
        ));
        assert!(matches!(
            fixture_fixed_children::<8>(&invalid, 1, 0, 0, &allowed),
            Err(ReaderTextError::Oversize)
        ));
        assert_eq!(checks.get(), 0);
    }

    #[test]
    fn observation_stamps_cannot_cross_owners_or_survive_retirement(
    ) -> std::result::Result<(), &'static str> {
        let first = ObservationLifetime::new();
        let second = ObservationLifetime::new();
        let old = first.stamp().ok_or("initial observation epoch")?;
        assert!(first.matches(&old));
        assert!(!second.matches(&old));
        first.advance();
        let current = first.stamp().ok_or("second observation epoch")?;
        assert!(!first.matches(&old));
        first.revoke_if_original(&old);
        assert!(first.matches(&current));
        first.revoke_if_original(&current);
        assert!(!first.matches(&current));
        drop(first);
        assert!(old.owner.upgrade().is_none());
        assert!(current.owner.upgrade().is_none());
        Ok(())
    }

    #[test]
    fn observation_epoch_overflow_poison_is_permanent() {
        let owner = ObservationLifetime::new();
        owner.epoch.set(Some(u64::MAX));
        let last = owner.stamp();
        assert!(last.is_some());
        owner.advance();
        assert!(owner.stamp().is_none());
        owner.advance();
        assert!(owner.stamp().is_none());
    }

    #[test]
    fn notice_serial_is_monotonic_and_permanently_poisoned_on_overflow() {
        let serial = std::cell::Cell::new(Some(u64::MAX - 1));
        advance_notice_serial(&serial);
        assert_eq!(serial.get(), Some(u64::MAX));
        advance_notice_serial(&serial);
        assert_eq!(serial.get(), None);
        advance_notice_serial(&serial);
        assert_eq!(serial.get(), None);
    }

    #[test]
    fn native_structural_pair_rejects_non_element_without_retaining_handles() {
        let value = CFString::new("not an AX element");
        let mut focus = std::ptr::null();
        let mut window = std::ptr::null();
        let status = unsafe {
            safe_reader_focus_window(
                value.as_concrete_TypeRef() as AXUIElementRef,
                &mut focus,
                &mut window,
            )
        };
        assert_ne!(status, AX_ERROR_SUCCESS);
        assert!(focus.is_null() && window.is_null());
    }

    #[test]
    fn native_notification_callback_changes_only_content_free_serial() {
        let before = notice_serial();
        // The callback intentionally never dereferences any argument.
        unsafe {
            wake(
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(
            notice_serial(),
            before.and_then(|value| value.checked_add(1))
        );
    }

    #[test]
    fn malformed_cf_values_are_not_reader_objects_or_ranges() {
        let number = CFNumber::from(42i64);
        let ptr = number.as_concrete_TypeRef() as CFTypeRef;
        assert!(!unsafe { safe_reader_is_element(ptr) });
        assert_eq!(unsafe { safe_reader_string_length(ptr) }, -1);
        let mut range = NativeRange::default();
        assert!(!unsafe { safe_reader_extract_range(ptr, &mut range) });
    }

    #[test]
    fn direct_utf16_decode_is_exact_and_does_not_write_invalid_fragments() {
        let units = [0x0041, 0xd83d, 0xde00, 0x0065, 0x0301, 0x05d0, 0x05d1];
        let mut destination = [0u8; 21];
        let result = strict_utf16_into(&units, &mut destination);
        assert_eq!(result, Ok(12));
        assert_eq!(destination.get(..12), Some("A😀e\u{301}אב".as_bytes()));
        let mut unchanged = [42u8; 3];
        assert_eq!(
            strict_utf16_into(&[0xd83d], &mut unchanged),
            Err(ReaderTextError::Malformed)
        );
        assert_eq!(unchanged, [42; 3]);
        assert_eq!(
            strict_utf16_into(&units, &mut unchanged),
            Err(ReaderTextError::Oversize)
        );
        assert_eq!(unchanged, [42; 3]);
    }

    #[test]
    fn bounded_native_literal_comparison_preserves_exact_scalars() {
        for (actual, expected, result) in [
            ("AXTextArea", "AXTextArea", Ok(true)),
            ("AXSecureTextField", "AXTextArea", Ok(false)),
            ("A😀e\u{301}אב", "A😀e\u{301}אב", Ok(true)),
            ("e\u{301}", "é", Ok(false)),
            ("", "", Ok(true)),
        ] {
            let value = CFString::new(actual);
            let raw = AXElement::from_borrowed(value.as_concrete_TypeRef() as CFTypeRef);
            assert_eq!(fixture_matches_literal(&raw, expected), result);
        }
        let value = CFString::new(&"x".repeat(129));
        let raw = AXElement::from_borrowed(value.as_concrete_TypeRef() as CFTypeRef);
        assert_eq!(
            fixture_matches_literal(&raw, "x"),
            Err(ReaderTextError::Oversize)
        );
        let number = CFNumber::from(42i64);
        let raw = AXElement::from_borrowed(number.as_concrete_TypeRef() as CFTypeRef);
        assert_eq!(
            fixture_matches_literal(&raw, "42"),
            Err(ReaderTextError::Malformed)
        );
    }

    #[test]
    fn fixture_scalar_copy_rejects_wrong_type_and_oversize_without_truncation() {
        let number = CFNumber::from(42i64);
        let raw = AXElement::from_borrowed(number.as_concrete_TypeRef() as CFTypeRef);
        assert_eq!(
            fixture_bounded_string(&raw, 128),
            Err(ReaderTextError::Malformed)
        );
        for (text, limit, expected) in [
            ("", 0, Ok(String::new())),
            ("A😀e\u{301}אב", 7, Ok("A😀e\u{301}אב".to_owned())),
            ("A😀e\u{301}אב", 6, Err(ReaderTextError::Oversize)),
            ("😀", 1, Err(ReaderTextError::Oversize)),
        ] {
            let value = CFString::new(text);
            let raw = AXElement::from_borrowed(value.as_concrete_TypeRef() as CFTypeRef);
            assert_eq!(fixture_bounded_string(&raw, limit), expected);
        }
        let value = CFString::new(&"x".repeat(129));
        let raw = AXElement::from_borrowed(value.as_concrete_TypeRef() as CFTypeRef);
        assert_eq!(
            fixture_bounded_string(&raw, 129),
            Err(ReaderTextError::Oversize)
        );
    }

    #[test]
    fn foreground_identity_fallback_and_conflict() {
        assert_eq!(reconcile_foreground(None, Some(42)), Some(42));
        assert_eq!(reconcile_foreground(Some(42), None), Some(42));
        assert_eq!(reconcile_foreground(Some(42), Some(42)), Some(42));
        assert_eq!(reconcile_foreground(Some(42), Some(43)), None);
        assert_eq!(reconcile_foreground(None, None), None);
    }
    #[test]
    fn native_text_errors_preserve_permission_and_provider_uncertainty() {
        assert_eq!(text_error(-25211), ReaderTextError::PermissionDenied);
        assert_eq!(text_error(-25213), ReaderTextError::Unsupported);
        assert_eq!(text_error(AX_ERROR_NO_VALUE), ReaderTextError::Missing);
        assert_eq!(
            text_error(AX_ERROR_INVALID_UI_ELEMENT),
            ReaderTextError::Stale
        );
        assert_eq!(text_error(-25204), ReaderTextError::Unavailable);
    }
}
