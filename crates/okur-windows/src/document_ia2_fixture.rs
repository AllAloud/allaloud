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
    let expected: String = (0..2049)
        .flat_map(|i| [char::from(b'a' + (i % 23) as u8), 'é', '😀', 'e', '\u{301}'])
        .collect();
    let expected_units: Vec<u16> = expected.encode_utf16().collect();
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
        "<!doctype html><meta charset=utf-8><title>{title}</title><textarea aria-label='Synthetic text' rows=10 cols=80>{expected}</textarea>"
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
    let _apartment = crate::com::Mta::enter().map_err(|e| format!("COM: {e}"))?;
    let title_units: Vec<u16> = title.encode_utf16().collect();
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
