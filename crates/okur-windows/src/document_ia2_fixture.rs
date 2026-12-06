//! Opt-in native capability test of an isolated Chromium process.
//! It never uses foreground lookup, an existing browser profile, keyboard
//! input, or a user's existing document. No production authority is implied.
use crate::document_text_probe::{decode_fixture_utf8, MAX_PROBE_UTF16};
use okur_core::semantic_contract::CancellationToken;
use std::cell::Cell;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
};
use xa11y_windows::ia2::{FixtureIa2Node, Ia2RangeError};

// Serialize only opt-in synthetic browser fixtures in this process;
// never a runtime, provider or keyboard-path lock.
static FIXTURE_BROWSER_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct WindowQuery<'a> {
    pid: u32,
    title: &'a [u16],
    found: Option<HWND>,
    ambiguous: bool,
}

fn matches_fixture(hwnd: HWND, pid: u32, title: &[u16]) -> bool {
    let mut actual_pid = 0;
    // SAFETY: read-only query, initialized PID output.
    if unsafe { GetWindowThreadProcessId(hwnd, Some(&mut actual_pid)) } == 0 || actual_pid != pid {
        return false;
    }
    let mut text = [0u16; 256];
    // SAFETY: only query a window of the exact owned fixture process.
    let length = unsafe { GetWindowTextW(hwnd, &mut text) };
    usize::try_from(length)
        .ok()
        .and_then(|n| text.get(..n))
        .is_some_and(|value| value.starts_with(title))
}

unsafe extern "system" fn find_fixture(hwnd: HWND, param: LPARAM) -> BOOL {
    // SAFETY: synchronous EnumWindows callback, query lives for the call.
    let query = unsafe { &mut *(param.0 as *mut WindowQuery<'_>) };
    if matches_fixture(hwnd, query.pid, query.title) {
        if query.found.is_some() {
            query.ambiguous = true;
        } else {
            query.found = Some(hwnd);
        }
    }
    BOOL(1)
}

fn exact_render(pid: u32, title: &[u16]) -> Option<HWND> {
    let mut query = WindowQuery {
        pid,
        title,
        found: None,
        ambiguous: false,
    };
    // SAFETY: callback borrows query only during synchronous enumeration.
    unsafe {
        EnumWindows(
            Some(find_fixture),
            LPARAM(std::ptr::addr_of_mut!(query) as isize),
        )
    }
    .ok()?;
    if query.ambiguous {
        return None;
    }
    let top = query.found?;
    let mut after = None;
    let mut selected = None;
    // A tiny fixture has a single visible render child. Ambiguity and
    // enumeration exhaustion are errors, not a substitute target.
    for _ in 0..32 {
        // SAFETY: read-only enumeration below the exact owned top window.
        let Ok(child) = (unsafe {
            FindWindowExW(
                Some(top),
                after,
                w!("Chrome_RenderWidgetHostHWND"),
                PCWSTR::null(),
            )
        }) else {
            return selected;
        };
        if unsafe { IsWindowVisible(child) }.as_bool() {
            if selected.is_some() {
                return None;
            }
            selected = Some(child);
        }
        after = Some(child);
    }
    None
}

struct Browser {
    process: Option<Child>,
    directory: PathBuf,
}
impl Browser {
    fn close(&mut self) -> Result<(), String> {
        if let Some(child) = self.process.as_mut() {
            if child
                .try_wait()
                .map_err(|e| format!("fixture process state: {e}"))?
                .is_none()
            {
                child
                    .kill()
                    .map_err(|e| format!("owned browser stop: {e}"))?;
            }
            child
                .wait()
                .map_err(|e| format!("owned browser reap: {e}"))?;
            self.process = None;
        }
        // Only the newly created private profile. Chromium descendants may
        // still hold files briefly; do not kill any unrelated process.
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match std::fs::remove_dir_all(&self.directory) {
                Ok(()) => return Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                Err(error) if Instant::now() >= deadline => {
                    return Err(format!("fixture cleanup: {error}"))
                }
                Err(_) => std::thread::sleep(Duration::from_millis(25)),
            }
        }
    }
}
impl Drop for Browser {
    fn drop(&mut self) {
        if let Err(error) = self.close() {
            eprintln!("{error}");
        }
    }
}

fn browser_executable() -> Result<PathBuf, String> {
    for base in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(base) = std::env::var_os(base) {
            let executable = PathBuf::from(base).join("Google/Chrome/Application/chrome.exe");
            if executable.is_file() {
                return Ok(executable);
            }
        }
    }
    Err("native Chromium fixture blocked: Chrome not installed".to_owned())
}

/// Start only a newly created private Chromium profile and local fixture.
fn launch_owned_browser(body: &str) -> Result<(Browser, u32, Vec<u16>), String> {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "fixture clock unavailable".to_owned())?
        .as_nanos();
    let title = format!("AllAloud-IA2-fixture-{}-{nonce}", std::process::id());
    let directory = std::env::temp_dir().join(&title);
    std::fs::create_dir(&directory).map_err(|e| format!("fixture directory: {e}"))?;
    let mut browser = Browser {
        process: None,
        directory,
    };
    let page = browser.directory.join("fixture.html");
    std::fs::write(&page, format!(
        "<!doctype html><meta charset=utf-8><title>Isolated fixture loading</title><body>{body}<script>document.title='{title}'</script></body>"
    )).map_err(|e| format!("fixture HTML: {e}"))?;
    let executable = browser_executable()?;
    let child = Command::new(executable)
        .arg(format!(
            "--user-data-dir={}",
            browser.directory.join("profile").display()
        ))
        .args([
            "--new-window",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-mode",
            "--disable-background-networking",
            "--force-renderer-accessibility",
        ])
        .arg(page)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("owned Chromium start: {e}"))?;
    let pid = child.id();
    browser.process = Some(child);
    let title_units: Vec<u16> = title.encode_utf16().collect();
    Ok((browser, pid, title_units))
}

fn find_field(
    node: FixtureIa2Node,
    extent: i32,
    depth: usize,
    remaining: &mut usize,
    current: &impl Fn() -> bool,
) -> Result<Option<FixtureIa2Node>, Ia2RangeError> {
    if depth > 8 || *remaining == 0 {
        return Err(Ia2RangeError::InvalidBudget);
    }
    *remaining -= 1;
    match node.text_extent(current) {
        Ok(length) if length == extent => return Ok(Some(node)),
        Ok(_) | Err(Ia2RangeError::Unsupported) => {}
        Err(error) => return Err(error),
    }
    let count = node.child_count(current)?;
    for index in 0..count {
        let child = node.child_at(index, current)?;
        if let Some(field) = find_field(child, extent, depth + 1, remaining, current)? {
            return Ok(Some(field));
        }
    }
    Ok(None)
}

pub(super) const BUTTON_NAME: &str = "Synthetic native button";

pub(super) struct OwnedButton<'a> {
    pub button: &'a FixtureIa2Node,
    pub current: &'a dyn Fn() -> bool,
}

fn find_button(
    node: FixtureIa2Node,
    depth: usize,
    remaining: &mut usize,
    current: &impl Fn() -> bool,
) -> Result<Option<FixtureIa2Node>, Ia2RangeError> {
    if depth > 8 || *remaining == 0 {
        return Err(Ia2RangeError::InvalidBudget);
    }
    *remaining -= 1;
    match node.role(current) {
        Ok(0x2b) => {
            let units = BUTTON_NAME.encode_utf16().count();
            let name = node.fixture_button_name(units, current)?;
            if name.iter().copied().eq(BUTTON_NAME.encode_utf16()) {
                return Ok(Some(node));
            }
            return Err(Ia2RangeError::Stale);
        }
        // A generic container may have a provider-specific role. Do not
        // identify it as a button; independently validate its indexed
        // children. This is target discovery, not complete tree coverage.
        Ok(_) | Err(Ia2RangeError::Unsupported) => {}
        Err(error) => return Err(error),
    }
    let count = node.child_count(current)?;
    for index in 0..count {
        let child = node.child_at(index, current)?;
        if let Some(button) = find_button(child, depth + 1, remaining, current)? {
            return Ok(Some(button));
        }
    }
    Ok(None)
}

/// Real native provider, private HTML and browser profile only. This
/// fixture supplies a known button, not evidence of arbitrary user focus.
/// No OS keys or actions are sent by this helper.
pub(super) fn with_owned_button(
    exercise: impl FnOnce(OwnedButton<'_>) -> Result<(), String>,
) -> Result<(), String> {
    let _fixture = FIXTURE_BROWSER_LOCK
        .lock()
        .map_err(|_| "previous owned fixture failed")?;
    let body = format!("<button aria-label='{BUTTON_NAME}' autofocus>{BUTTON_NAME}</button>");
    let (mut browser, pid, title) = launch_owned_browser(&body)?;
    let apartment = crate::com::Mta::enter().map_err(|e| format!("COM: {e}"))?;
    let journal = Cell::new(1u64);
    let original = journal.get();
    let deadline = Instant::now() + Duration::from_secs(30);
    // Diagnostics are bounded counts and failure classes only. Do not
    // conflate a missing window, provider or button with a failed query.
    let mut attempts = 0u32;
    let mut render_seen = 0u32;
    let mut root_seen = 0u32;
    let mut button_absent = 0u32;
    let mut last_failure = None;
    let (render, button) = loop {
        attempts = attempts.saturating_add(1);
        if browser
            .process
            .as_mut()
            .ok_or("fixture process missing")?
            .try_wait()
            .map_err(|e| format!("fixture process: {e}"))?
            .is_some()
        {
            return Err("owned Chromium exited before button readiness".into());
        }
        if let Some(render) = exact_render(pid, &title) {
            render_seen = render_seen.saturating_add(1);
            let current = || exact_render(pid, &title) == Some(render) && journal.get() == original;
            match FixtureIa2Node::open_render(render, current) {
                Ok(root) => {
                    root_seen = root_seen.saturating_add(1);
                    let mut remaining = 64;
                    match find_button(root, 0, &mut remaining, &current) {
                        Ok(Some(button)) => break (render, button),
                        Ok(None) => button_absent = button_absent.saturating_add(1),
                        Err(error @ (Ia2RangeError::Stale | Ia2RangeError::Unsupported)) => {
                            last_failure = Some(error)
                        }
                        Err(error) => return Err(format!("fixture button: {error:?}")),
                    }
                }
                Err(error) => last_failure = Some(error),
            }
        }
        if Instant::now() >= deadline {
            return Err(format!("owned native button readiness timeout: attempts={attempts} render_seen={render_seen} root_seen={root_seen} button_absent={button_absent} last_failure={last_failure:?}"));
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let current = || exact_render(pid, &title) == Some(render) && journal.get() == original;
    let result = exercise(OwnedButton {
        button: &button,
        current: &current,
    });
    drop(button);
    drop(apartment);
    let cleanup = browser.close();
    result.and(cleanup)
}

pub(super) struct OwnedField<'a> {
    pub field: &'a FixtureIa2Node,
    pub expected: &'a str,
    pub expected_units: &'a [u16],
    pub cancel: &'a CancellationToken,
    pub current: &'a dyn Fn() -> bool,
    pub journal: &'a Cell<u64>,
    pub original: u64,
}

/// The exercise receives only the pinned owned fixture. Its native
/// references, COM apartment and private profile outlive the exercise.
pub(super) fn with_owned_field(
    exercise: impl FnOnce(OwnedField<'_>) -> Result<(), String>,
) -> Result<(), String> {
    let _fixture = FIXTURE_BROWSER_LOCK
        .lock()
        .map_err(|_| "previous owned fixture failed")?;
    let expected: String = (0..2049)
        .flat_map(|i| [char::from(b'a' + (i % 23) as u8), 'é', '😀', 'e', '\u{301}'])
        .collect();
    let expected_units: Vec<u16> = expected.encode_utf16().collect();
    let body =
        format!("<textarea aria-label='Synthetic text' rows=10 cols=80>{expected}</textarea>");
    let (mut browser, pid, title_units) = launch_owned_browser(&body)?;
    let _apartment = crate::com::Mta::enter().map_err(|e| format!("COM: {e}"))?;
    let cancel = CancellationToken::new();
    let journal = Cell::new(1u64);
    let original = journal.get();
    let extent = i32::try_from(expected_units.len()).map_err(|_| "fixture extent")?;
    let deadline = Instant::now() + Duration::from_secs(30);
    // Only readiness retries, before pinning the original root/field.
    let (render, field) = loop {
        if browser
            .process
            .as_mut()
            .ok_or("fixture process missing")?
            .try_wait()
            .map_err(|e| format!("fixture process: {e}"))?
            .is_some()
        {
            return Err("owned Chromium exited before readiness".to_owned());
        }
        if let Some(render) = exact_render(pid, &title_units) {
            let current = || {
                exact_render(pid, &title_units) == Some(render)
                    && journal.get() == original
                    && !cancel.is_cancelled()
            };
            if let Ok(root) = FixtureIa2Node::open_render(render, current) {
                let mut remaining = 64;
                match find_field(root, extent, 0, &mut remaining, &current) {
                    Ok(Some(field)) => break (render, field),
                    Ok(None) | Err(Ia2RangeError::Unsupported | Ia2RangeError::Stale) => {}
                    Err(error) => return Err(format!("fixture structure: {error:?}")),
                }
            }
        }
        if Instant::now() >= deadline {
            return Err("native Chromium IA2 fixture readiness timed out".to_owned());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let current = || {
        exact_render(pid, &title_units) == Some(render)
            && journal.get() == original
            && !cancel.is_cancelled()
    };
    let result = exercise(OwnedField {
        field: &field,
        expected: &expected,
        expected_units: &expected_units,
        cancel: &cancel,
        current: &current,
        journal: &journal,
        original,
    });
    drop(field);
    drop(_apartment);
    let cleanup = browser.close();
    result.and(cleanup)
}

#[test]
#[ignore = "requires explicit owned Chromium fixture qualification; no existing browser session"]
fn native_chromium_ia2_complete_unicode_ranges() -> Result<(), String> {
    with_owned_field(exercise_direct)
}

fn exercise_direct(case: OwnedField<'_>) -> Result<(), String> {
    let OwnedField {
        field,
        expected,
        expected_units,
        cancel,
        current,
        journal,
        original,
    } = case;
    let native_id = field.native_id();
    let clock = Instant::now();
    let mut covered = 0usize;
    let mut utf8 = 0usize;
    let mut pages = 0usize;
    let mut largest = 0usize;
    let mut scratch = [0u8; MAX_PROBE_UTF16 * 3];
    while covered < expected_units.len() {
        let mut count = (expected_units.len() - covered).min(MAX_PROBE_UTF16);
        let (reply, end) = loop {
            let end = covered.checked_add(count).ok_or("fixture boundary")?;
            let start_native = i32::try_from(covered).map_err(|_| "fixture start")?;
            let end_native = i32::try_from(end).map_err(|_| "fixture end")?;
            match field.read_utf16_range(start_native, end_native, current) {
                Ok(reply) => break (reply, end),
                Err(Ia2RangeError::InvalidBoundary) if count > 1 => count /= 2,
                Err(error) => return Err(format!("native range: {error:?}")),
            }
        };
        assert_eq!(expected_units.get(covered..end), Some(&*reply));
        let stats = decode_fixture_utf8(&reply, &mut scratch, cancel)
            .map_err(|e| format!("fixture decode: {e:?}"))?;
        let next_utf8 = utf8.checked_add(stats.utf8_bytes).ok_or("UTF8 boundary")?;
        assert_eq!(
            expected.as_bytes().get(utf8..next_utf8),
            scratch.get(..stats.utf8_bytes)
        );
        covered = end;
        utf8 = next_utf8;
        largest = largest.max(stats.utf16_units);
        pages += 1;
        assert_eq!(field.native_id(), native_id);
    }
    assert_eq!(covered, expected_units.len());
    assert_eq!(utf8, expected.len());
    assert!(pages > 1 && largest <= MAX_PROBE_UTF16);
    println!("DOC-P01 IA2 complete fixture: units={covered} utf8_bytes={utf8} pages={pages} max_reply_units={largest} elapsed_us={}", clock.elapsed().as_micros());
    // Independent cancellation immediately after a real reply. This is a
    // local cancellation witness, not proof that a blocked COM call stops.
    let post_cancel = CancellationToken::new();
    let still_current = || current() && !post_cancel.is_cancelled();
    assert_eq!(
        field
            .read_utf16_range_observed(0, 1, still_current, || {
                let _ = post_cancel.cancel();
            })
            .err(),
        Some(Ia2RangeError::Stale)
    );
    assert!(post_cancel.is_cancelled());
    assert_eq!(
        field.read_utf16_range(0, 1, still_current).err(),
        Some(Ia2RangeError::Stale)
    );

    // Revocation immediately after a real native reply; no returned text.
    // The journal is fixture-owned, not a claimed native mutation event.
    assert_eq!(
        field
            .read_utf16_range_observed(0, 1, current, || journal.set(original + 1))
            .err(),
        Some(Ia2RangeError::Stale)
    );
    assert_eq!(
        field.read_utf16_range(0, 1, current).err(),
        Some(Ia2RangeError::Stale)
    );
    Ok(())
}

pub(super) const STRUCTURAL_FIELDS: usize = 257;

pub(super) struct OwnedStructure<'a> {
    pub root: FixtureIa2Node,
    pub current: &'a dyn Fn() -> bool,
    pub cancel: &'a CancellationToken,
    reopen_root: &'a dyn Fn() -> Result<FixtureIa2Node, Ia2RangeError>,
}

type OriginalRootOpener<'a> =
    dyn Fn(&dyn Fn() -> bool) -> Result<FixtureIa2Node, Ia2RangeError> + 'a;

/// A ready, privately owned fixture, without a retained COM root.
/// Readiness is a separate short probe. The eventual shared transfer
/// must reserve its native ownership storage before invoking open_original.
pub(super) struct OwnedStructureOrigin<'a> {
    pub current: &'a dyn Fn() -> bool,
    pub cancel: &'a CancellationToken,
    open: &'a OriginalRootOpener<'a>,
}

impl OwnedStructureOrigin<'_> {
    /// The caller supplies validation of the actual transfer-lifetime
    /// reservation. This is not a replacement for that reservation, and
    /// does not grant permission to acquire arbitrary native objects.
    pub(super) fn open_original(
        &self,
        reservation_current: &dyn Fn() -> bool,
    ) -> Result<FixtureIa2Node, Ia2RangeError> {
        (self.open)(reservation_current)
    }
}

/// Only the owned synthetic document, with its original native root.
/// Retain the previously accepted standalone fixture boundary; newer
/// linked tests should use with_owned_structure_origin instead.
pub(super) fn with_owned_structure(
    exercise: impl FnOnce(OwnedStructure<'_>) -> Result<(), String>,
) -> Result<(), String> {
    with_owned_structure_origin(|origin| {
        let root = origin
            .open_original(origin.current)
            .map_err(|e| format!("root: {e:?}"))?;
        let reopen_root = || origin.open_original(origin.current);
        exercise(OwnedStructure {
            root,
            current: origin.current,
            cancel: origin.cancel,
            reopen_root: &reopen_root,
        })
    })
}

pub(super) fn with_owned_structure_origin(
    exercise: impl FnOnce(OwnedStructureOrigin<'_>) -> Result<(), String>,
) -> Result<(), String> {
    use std::fmt::Write;
    let _fixture = FIXTURE_BROWSER_LOCK
        .lock()
        .map_err(|_| "previous owned fixture failed")?;
    let mut body = String::new();
    for index in 0..STRUCTURAL_FIELDS {
        write!(&mut body,
            "<textarea aria-label='Synthetic field {index:04}' rows=1 cols=24>field-{index:04}</textarea>"
        ).map_err(|_| "fixture HTML construction")?;
    }
    let (mut browser, pid, title) = launch_owned_browser(&body)?;
    let apartment = crate::com::Mta::enter().map_err(|e| format!("COM: {e}"))?;
    let cancel = CancellationToken::new();
    let journal = Cell::new(1u64);
    let original = journal.get();
    let deadline = Instant::now() + Duration::from_secs(30);
    let (render, original_id) = loop {
        if browser
            .process
            .as_mut()
            .ok_or("fixture process missing")?
            .try_wait()
            .map_err(|e| format!("fixture process: {e}"))?
            .is_some()
        {
            return Err("owned Chromium exited before structure readiness".to_owned());
        }
        if let Some(render) = exact_render(pid, &title) {
            let current = || exact_render(pid, &title) == Some(render);
            if let Ok(root) = FixtureIa2Node::open_render(render, current) {
                if root.child_count(current).is_ok_and(|count| count > 0) {
                    // Copy the bounded numeric identity only. Drop the
                    // readiness COM object before the transfer is begun.
                    let original_id = root.native_id();
                    drop(root);
                    break (render, original_id);
                }
            }
        }
        if Instant::now() >= deadline {
            return Err("native structural fixture readiness timed out".to_owned());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let current = || {
        exact_render(pid, &title) == Some(render)
            && !cancel.is_cancelled()
            && journal.get() == original
    };
    let open = |reservation_current: &dyn Fn() -> bool| {
        let valid = || current() && reservation_current();
        if !valid() {
            return Err(Ia2RangeError::Stale);
        }
        let root = FixtureIa2Node::open_render(render, valid)?;
        // No rebinding to a different root on the same render HWND.
        if root.native_id() != original_id || !valid() {
            return Err(Ia2RangeError::Stale);
        }
        Ok(root)
    };
    let result = exercise(OwnedStructureOrigin {
        current: &current,
        cancel: &cancel,
        open: &open,
    });
    drop(apartment);
    let cleanup = browser.close();
    result.and(cleanup)
}

/// Independent bounded structural fixture. The native tree may contain
/// additional browser wrappers; all of their child extents are verified,
/// and every one of the independently generated editable fields is
/// checked in document order, not inferred from a reported count.
#[test]
#[ignore = "explicit owned Chromium structural qualification; not an ordinary unit test"]
fn native_chromium_ia2_complete_structural_walk() -> Result<(), String> {
    with_owned_structure(exercise_structure)
}

fn exercise_structure(case: OwnedStructure<'_>) -> Result<(), String> {
    use xa11y_windows::ia2::{
        FixtureIa2Enter, FixtureIa2Frame, FixtureIa2Record, FixtureIa2Walker,
    };
    const FIELDS: usize = STRUCTURAL_FIELDS;
    const STACK: usize = 16;
    let OwnedStructure {
        root,
        current,
        cancel,
        reopen_root,
    } = case;
    let mut storage: [Option<FixtureIa2Frame>; STACK] = std::array::from_fn(|_| None);
    let storage_bytes = std::mem::size_of_val(&storage);
    let clock = Instant::now();
    let mut walk = FixtureIa2Walker::start(root, &mut storage, current)
        .map_err(|e| format!("walk start: {e:?}"))?;
    let mut oracle: [Option<(FixtureIa2Enter, i32)>; STACK] = [None; STACK];
    let mut depth = 0usize;
    let mut deepest = 0usize;
    let mut entered = 0u64;
    let mut left = 0u64;
    let mut fields = 0usize;
    while let Some(record) = walk.prepare().map_err(|e| format!("walk prepare: {e:?}"))? {
        let before = walk.accepted_nodes();
        // Retry must return the exact acquired record, without advancing.
        assert_eq!(
            walk.prepare().map_err(|e| format!("walk retry: {e:?}"))?,
            Some(record)
        );
        assert_eq!(walk.accepted_nodes(), before);
        match record {
            FixtureIa2Record::Enter(entry) => {
                assert_eq!(entry.occurrence, entered);
                assert_eq!(entry.depth, depth + 1);
                if depth == 0 {
                    assert!(entry.parent_occurrence.is_none() && entry.parent_native_id.is_none());
                    assert_eq!(entry.ordinal, 0);
                    // A forged leave cannot consume this pending enter.
                    let wrong = FixtureIa2Record::Leave {
                        native_id: entry.native_id,
                        occurrence: entry.occurrence,
                        depth: entry.depth,
                    };
                    assert_eq!(walk.accept(wrong), Err(Ia2RangeError::Stale));
                    assert_eq!(walk.accepted_nodes(), before);
                } else {
                    let (parent, ordinal) = oracle
                        .get_mut(depth - 1)
                        .and_then(Option::as_mut)
                        .ok_or("oracle parent missing")?;
                    assert_eq!(entry.parent_occurrence, Some(parent.occurrence));
                    assert_eq!(entry.parent_native_id, Some(parent.native_id));
                    assert_eq!(entry.ordinal, *ordinal);
                    *ordinal = ordinal.checked_add(1).ok_or("oracle ordinal overflow")?;
                }
                let slot = oracle.get_mut(depth).ok_or("oracle depth exhausted")?;
                assert!(slot.is_none());
                *slot = Some((entry, 0));
                depth += 1;
                deepest = deepest.max(depth);
                entered += 1;
                if entry.role == 0x2a {
                    assert!(fields < FIELDS);
                    let expected = format!("field-{fields:04}");
                    let node = walk.pending_node().ok_or("pending field missing")?;
                    assert_eq!(node.native_id(), entry.native_id);
                    let extent = node
                        .text_extent(current)
                        .map_err(|e| format!("field extent: {e:?}"))?;
                    assert_eq!(extent as usize, expected.encode_utf16().count());
                    let reply = node
                        .read_utf16_range(0, extent, current)
                        .map_err(|e| format!("field text: {e:?}"))?;
                    assert!(reply.iter().copied().eq(expected.encode_utf16()));
                    fields += 1;
                }
            }
            FixtureIa2Record::Leave {
                native_id,
                occurrence,
                depth: native_depth,
            } => {
                assert_eq!(native_depth, depth);
                depth = depth.checked_sub(1).ok_or("oracle underflow")?;
                let (entry, consumed) = oracle
                    .get_mut(depth)
                    .and_then(Option::take)
                    .ok_or("oracle leave without enter")?;
                assert_eq!(entry.native_id, native_id);
                assert_eq!(entry.occurrence, occurrence);
                assert_eq!(entry.child_count, consumed);
                left += 1;
            }
        }
        walk.accept(record)
            .map_err(|e| format!("walk accept: {e:?}"))?;
    }
    assert_eq!(fields, FIELDS);
    assert_eq!(entered, left);
    assert_eq!(walk.accepted_nodes(), entered);
    assert!(walk.declared_end());
    assert_eq!(depth, 0);
    assert!(oracle.iter().all(Option::is_none));
    drop(walk);
    assert!(storage.iter().all(Option::is_none));
    println!("DOC-P01 IA2 structural fixture: fields={fields} nodes={entered} depth={deepest} scratch_cell_bytes={storage_bytes} elapsed_us={}", clock.elapsed().as_micros());

    // An independent acquisition with insufficient scratch fails closed:
    // the original root's children must not be silently treated as end.
    let root = reopen_root().map_err(|e| format!("root: {e:?}"))?;
    let mut tiny = [None];
    let mut walk = FixtureIa2Walker::start(root, &mut tiny, current)
        .map_err(|e| format!("tiny walk: {e:?}"))?;
    let first = walk
        .prepare()
        .map_err(|e| format!("tiny root: {e:?}"))?
        .ok_or("tiny root missing")?;
    walk.accept(first)
        .map_err(|e| format!("tiny accept: {e:?}"))?;
    assert_eq!(walk.prepare(), Err(Ia2RangeError::InvalidBudget));
    assert!(!walk.declared_end());
    drop(walk);
    assert!(tiny.iter().all(Option::is_none));

    // Revoke after native acquisition but before continuation commit.
    let root = reopen_root().map_err(|e| format!("root: {e:?}"))?;
    let mut walk = FixtureIa2Walker::start(root, &mut storage, current)
        .map_err(|e| format!("cancel walk: {e:?}"))?;
    let pending = walk
        .prepare()
        .map_err(|e| format!("cancel prepare: {e:?}"))?
        .ok_or("cancel pending missing")?;
    let _ = cancel.cancel();
    assert_eq!(walk.accept(pending), Err(Ia2RangeError::Stale));
    assert_eq!(walk.prepare(), Err(Ia2RangeError::Stale));
    assert_eq!(walk.accepted_nodes(), 0);
    assert!(!walk.declared_end());
    drop(walk);
    assert!(storage.iter().all(Option::is_none));
    Ok(())
}
