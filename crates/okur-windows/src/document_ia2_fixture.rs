//! Opt-in native capability test of an isolated Chromium process.
//! Structural tests never use foreground lookup, an existing browser profile,
//! keyboard input, or a user's existing document. The explicit reading
//! fixture alone may request activation of its own private window before admission. No production authority is implied.
use crate::document_text_probe::{decode_fixture_utf8, MAX_PROBE_UTF16};
use okur_core::semantic_contract::CancellationToken;
use std::cell::Cell;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, GetClassNameW, GetWindowTextW, GetWindowThreadProcessId,
    IsWindowVisible,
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

fn exact_top(pid: u32, title: &[u16]) -> Option<HWND> {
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
    query.found
}

fn exact_render(pid: u32, title: &[u16]) -> Option<HWND> {
    let top = exact_top(pid, title)?;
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
    // Filesystem retirement has one bounded attempt. Drop cannot restart
    // the cleanup clock after a failed explicit close.
    cleanup_result: Option<Result<(), String>>,
}
impl Browser {
    fn close(&mut self) -> Result<(), String> {
        if let Some(result) = &self.cleanup_result {
            return result.clone();
        }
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
        let result = loop {
            match std::fs::remove_dir_all(&self.directory) {
                Ok(()) => break Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => break Ok(()),
                Err(error) if Instant::now() >= deadline => {
                    break Err(format!("fixture cleanup: {error}"));
                }
                Err(_) => std::thread::sleep(Duration::from_millis(25)),
            }
        };
        self.cleanup_result = Some(result.clone());
        result
    }
}
impl Drop for Browser {
    fn drop(&mut self) {
        if let Err(error) = self.close() {
            eprintln!("{error}");
        }
    }
}

/// Private synthetic fixture only. Never select the user's default browser.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum FixtureBrowser {
    Chrome,
    Edge,
}

fn browser_executable(selection: FixtureBrowser) -> Result<PathBuf, String> {
    let relative = match selection {
        FixtureBrowser::Chrome => "Google/Chrome/Application/chrome.exe",
        FixtureBrowser::Edge => "Microsoft/Edge/Application/msedge.exe",
    };
    for base in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(base) = std::env::var_os(base) {
            let executable = PathBuf::from(base).join(relative);
            if executable.is_file() {
                return Ok(executable);
            }
        }
    }
    Err(format!(
        "native Chromium fixture blocked: {selection:?} not installed"
    ))
}

fn verify_edge_process(child: &Child, expected_image: (u32, u64)) -> Result<u64, String> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    use windows::Win32::System::SystemInformation::{
        IMAGE_FILE_MACHINE, IMAGE_FILE_MACHINE_AMD64, IMAGE_FILE_MACHINE_ARM64,
        IMAGE_FILE_MACHINE_UNKNOWN,
    };
    use windows::Win32::System::Threading::IsWow64Process2;
    let handle = HANDLE(child.as_raw_handle());
    let creation = fixture_creation(handle).ok_or("owned Edge creation unavailable")?;
    if fixture_process_image_identity(handle)? != expected_image {
        return Err("owned Edge image identity mismatch".into());
    }
    let mut session = 0;
    // SAFETY: the exact owned Child retains its original process handle;
    // the output is initialized and the PID cannot be recycled under it.
    unsafe { ProcessIdToSessionId(child.id(), &mut session) }
        .map_err(|e| format!("owned Edge session: {e}"))?;
    if crate::desktop::session_id() != Some(session) || session == 0 {
        return Err("owned Edge not in original interactive session".into());
    }
    let mut process = IMAGE_FILE_MACHINE::default();
    let mut native = IMAGE_FILE_MACHINE::default();
    // SAFETY: read-only query on the original retained process handle.
    unsafe { IsWow64Process2(handle, &mut process, Some(&mut native)) }
        .map_err(|e| format!("owned Edge architecture: {e}"))?;
    let expected = match std::env::consts::ARCH {
        "x86_64" => IMAGE_FILE_MACHINE_AMD64,
        "aarch64" => IMAGE_FILE_MACHINE_ARM64,
        _ => return Err("unsupported fixture native architecture".into()),
    };
    if process != IMAGE_FILE_MACHINE_UNKNOWN || native != expected {
        return Err(format!(
            "owned Edge not native: process={process:?} native={native:?}"
        ));
    }
    if !owned_edge_current(handle, creation) {
        return Err("owned Edge exited during identity verification".into());
    }
    eprintln!("owned Edge native image/session/architecture verified: {native:?}");
    Ok(creation)
}

fn owned_edge_current(handle: windows::Win32::Foundation::HANDLE, creation: u64) -> bool {
    use windows::Win32::Foundation::WAIT_TIMEOUT;
    use windows::Win32::System::Threading::WaitForSingleObject;
    // SAFETY: caller retains the exact original Child throughout all
    // acquisition/refetch and this read-only, zero-timeout observation.
    (unsafe { WaitForSingleObject(handle, 0) }) == WAIT_TIMEOUT
        && fixture_creation(handle) == Some(creation)
}

/// Restrict auxiliary browser files to the original disposable directory.
fn private_browser_temp(command: &mut Command, directory: &std::path::Path) -> Result<(), String> {
    let temp = directory.join("temp");
    std::fs::create_dir(&temp).map_err(|e| format!("fixture private browser temp: {e}"))?;
    command.env("TEMP", &temp).env("TMP", &temp);
    Ok(())
}

/// This disposable, local-only accessibility fixture has no dependency
/// on remotely downloaded browser components. Do not let an out-of-process
/// component update retain its private TEMP beyond the original browser.
fn configure_private_chromium(
    command: &mut Command,
    directory: &std::path::Path,
) -> Result<(), String> {
    private_browser_temp(command, directory)?;
    command
        .arg(format!(
            "--user-data-dir={}",
            directory.join("profile").display()
        ))
        .args([
            "--new-window",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-mode",
            "--disable-background-networking",
            "--disable-component-update",
            "--component-updater=disable-background-downloads",
            "--force-renderer-accessibility",
        ]);
    Ok(())
}

/// Start only a newly created private Chromium profile and local fixture.
fn launch_owned_browser(body: &str) -> Result<(Browser, u32, Vec<u16>), String> {
    launch_owned_browser_with(|file| std::io::Write::write_all(file, body.as_bytes()))
}

fn launch_owned_browser_with(
    body: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> Result<(Browser, u32, Vec<u16>), String> {
    launch_selected_browser_with(FixtureBrowser::Chrome, &|| true, body)
}

fn launch_selected_browser_with(
    selection: FixtureBrowser,
    preflight_current: &dyn Fn() -> bool,
    body: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> Result<(Browser, u32, Vec<u16>), String> {
    use std::io::Write;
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
        cleanup_result: None,
    };
    let page = browser.directory.join("fixture.html");
    // Stream the synthetic DOM to disk. A large fixture must not retain
    // a second, whole-document HTML string in the reader test process.
    let mut file = std::fs::File::create(&page).map_err(|e| format!("fixture HTML: {e}"))?;
    file.write_all(
        b"<!doctype html><meta charset=utf-8><title>Isolated fixture loading</title><body>",
    )
    .and_then(|()| body(&mut file))
    .and_then(|()| write!(file, "<script>document.title='{title}'</script></body>"))
    .map_err(|e| format!("fixture HTML: {e}"))?;
    drop(file);
    let executable = browser_executable(selection)?;
    let expected_image = if selection == FixtureBrowser::Edge {
        Some(fixture_image_identity(&executable)?)
    } else {
        None
    };
    if !preflight_current() {
        return Err("original native fixture retired before browser launch".into());
    }
    let mut command = Command::new(executable);
    configure_private_chromium(&mut command, &browser.directory)?;
    let child = command
        .arg(page)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("owned Chromium start: {e}"))?;
    let pid = child.id();
    browser.process = Some(child);
    if let Some(image) = expected_image {
        verify_edge_process(browser.process.as_ref().ok_or("owned Edge absent")?, image)?;
    }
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

fn firefox_fixture_window(pid: u32, title: &[u16]) -> Option<HWND> {
    let window = exact_top(pid, title)?;
    let mut class = [0u16; 64];
    // SAFETY: exact private fixture process, read-only class metadata.
    let count = unsafe { GetClassNameW(window, &mut class) };
    let length = usize::try_from(count).ok()?;
    if !class
        .get(..length)?
        .iter()
        .copied()
        .eq("MozillaWindowClass".encode_utf16())
    {
        return None;
    }
    Some(window)
}

/// A browser launcher may exit before its one direct UI child appears.
/// For a fixture, retain the original process handle throughout discovery;
/// PID, nonce title and image alone are not sufficient proof of ownership.
/// Never follow another generation of children or attach to a new profile.
struct FirefoxFixtureOwner {
    handle: crate::elevation::windows_impl::Owned,
    pid: u32,
    creation: u64,
    cleanup_owned: bool,
}

/// Compare exact file identity, not drive-letter, case, short-name or
/// architecture-dependent path spelling. Both handles must identify a
/// real file with a nonzero file index. No basename-based fallback.
fn fixture_image_identity(path: &std::path::Path) -> Result<(u32, u64), String> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let file = std::fs::File::open(path).map_err(|e| format!("fixture image open: {e}"))?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: original read-only file handle remains alive.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }
        .map_err(|e| format!("fixture image identity: {e}"))?;
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    if index == 0 {
        return Err("fixture image identity unavailable".into());
    }
    Ok((info.dwVolumeSerialNumber, index))
}

fn fixture_process_image_identity(
    handle: windows::Win32::Foundation::HANDLE,
) -> Result<(u32, u64), String> {
    use windows::core::PWSTR;
    use windows::Win32::System::Threading::{QueryFullProcessImageNameW, PROCESS_NAME_WIN32};
    let mut image = [0u16; 1024];
    let mut length = u32::try_from(image.len()).map_err(|_| "fixture image capacity")?;
    // SAFETY: retained process handle and bounded caller-owned output.
    unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(image.as_mut_ptr()),
            &mut length,
        )
    }
    .map_err(|e| format!("Firefox fixture image: {e}"))?;
    let actual = String::from_utf16(
        image
            .get(..usize::try_from(length).map_err(|_| "image length")?)
            .ok_or("image extent")?,
    )
    .map_err(|_| "Firefox fixture image Unicode")?;
    fixture_image_identity(std::path::Path::new(&actual))
}

fn fixture_creation(handle: windows::Win32::Foundation::HANDLE) -> Option<u64> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::GetProcessTimes;
    let (mut creation, mut exit, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: owned process handle and initialized outputs.
    unsafe { GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) }.ok()?;
    Some((u64::from(creation.dwHighDateTime) << 32) | u64::from(creation.dwLowDateTime))
}

impl FirefoxFixtureOwner {
    fn current(&self) -> bool {
        use windows::Win32::Foundation::WAIT_TIMEOUT;
        use windows::Win32::System::Threading::WaitForSingleObject;
        // SAFETY: retained process handle, zero timeout.
        (unsafe { WaitForSingleObject(self.handle.0, 0) }) == WAIT_TIMEOUT
            && fixture_creation(self.handle.0) == Some(self.creation)
    }
}
impl Drop for FirefoxFixtureOwner {
    fn drop(&mut self) {
        use windows::Win32::System::Threading::{TerminateProcess, WaitForSingleObject};
        // Only the independently verified original owned process object;
        // never reopen a PID for termination or kill by executable name.
        if self.cleanup_owned && self.current() {
            // SAFETY: this is the retained private fixture process handle.
            let stopped = unsafe { TerminateProcess(self.handle.0, 0) };
            if stopped.is_ok() {
                // SAFETY: bounded wait on that same owned process.
                let _ = unsafe { WaitForSingleObject(self.handle.0, 2000) };
            }
        }
    }
}

fn firefox_owner(
    launch: &Child,
    executable: &std::path::Path,
    title: &[u16],
) -> Result<Option<FirefoxFixtureOwner>, String> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    };
    let launch_creation = fixture_creation(HANDLE(launch.as_raw_handle()))
        .ok_or("original Firefox launcher stamp unavailable")?;
    let session = crate::desktop::session_id().ok_or("fixture session unavailable")?;
    let expected = fixture_image_identity(executable)?;
    // SAFETY: read-only process metadata snapshot; no process memory reads.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
        .map(crate::elevation::windows_impl::Owned)
        .map_err(|e| format!("fixture process snapshot: {e}"))?;
    let mut entry = PROCESSENTRY32W {
        dwSize: u32::try_from(std::mem::size_of::<PROCESSENTRY32W>())
            .map_err(|_| "process entry size")?,
        ..Default::default()
    };
    let mut found: Option<FirefoxFixtureOwner> = None;
    let mut more = match unsafe { Process32FirstW(snapshot.0, &mut entry) } {
        Ok(()) => true,
        Err(error) => return Err(format!("Firefox process discovery start: {error}")),
    };
    // Bound metadata discovery work; reject exhaustion, never silently
    // select a partial search as unique.
    for _ in 0..4096 {
        if !more {
            if let Some(owner) = found.as_mut() {
                if !owner.current() || firefox_fixture_window(owner.pid, title).is_none() {
                    return Err("Firefox fixture owner changed during discovery".into());
                }
                owner.cleanup_owned = true;
            }
            return Ok(found);
        }
        let pid = entry.th32ProcessID;
        if (pid == launch.id() || entry.th32ParentProcessID == launch.id())
            && firefox_fixture_window(pid, title).is_some()
        {
            let mut actual_session = 0;
            // SAFETY: read-only independent session check.
            unsafe { ProcessIdToSessionId(pid, &mut actual_session) }
                .map_err(|_| "Firefox fixture session query failed")?;
            if actual_session != session || found.is_some() {
                return Err("ambiguous or wrong-session Firefox fixture".into());
            }
            // SAFETY: only original launched process/direct child with
            // exact private fixture title; retain handle to prevent PID ABA.
            let handle = unsafe {
                OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE,
                    false,
                    pid,
                )
            }
            .map(crate::elevation::windows_impl::Owned)
            .map_err(|e| format!("fixture owner: {e}"))?;
            let creation =
                fixture_creation(handle.0).ok_or("Firefox process creation unavailable")?;
            if creation < launch_creation || (pid == launch.id() && creation != launch_creation) {
                return Err("Firefox fixture process-incarnation mismatch".into());
            }
            if fixture_process_image_identity(handle.0)? != expected {
                return Err("Firefox fixture executable file-identity mismatch".into());
            }
            if firefox_fixture_window(pid, title).is_none() {
                return Err("Firefox fixture window changed during ownership verification".into());
            }
            let candidate = FirefoxFixtureOwner {
                handle,
                pid,
                creation,
                cleanup_owned: false,
            };
            if !candidate.current() {
                return Err("Firefox fixture owner exited".into());
            }
            found = Some(candidate);
        }
        // SAFETY: next initialized entry of the same read-only snapshot.
        more = match unsafe { Process32NextW(snapshot.0, &mut entry) } {
            Ok(()) => true,
            Err(error)
                if error.code()
                    == windows::core::HRESULT::from_win32(
                        windows::Win32::Foundation::ERROR_NO_MORE_FILES.0,
                    ) =>
            {
                false
            }
            Err(error) => return Err(format!("Firefox process discovery: {error}")),
        };
    }
    Err("Firefox fixture process discovery budget exhausted".into())
}

#[derive(Default, Debug)]
struct FirefoxFieldProbe {
    nodes: usize,
    text_objects: usize,
    edit_objects: usize,
    exact_extent: usize,
    last_edit_extent: Option<i32>,
}

// The original fixture declares a single named editable field. Do not
// infer its identity from length alone (a document can have the same
// hypertext length). Collect only synthetic metadata for diagnostics.
fn find_firefox_field(
    node: FixtureIa2Node,
    extent: i32,
    depth: usize,
    probe: &mut FirefoxFieldProbe,
    current: &impl Fn() -> bool,
) -> Result<Option<FixtureIa2Node>, Ia2RangeError> {
    if depth > 8 || probe.nodes >= 64 {
        return Err(Ia2RangeError::InvalidBudget);
    }
    probe.nodes += 1;
    let role = node.role(current)?;
    let length = match node.text_extent(current) {
        Ok(length) => {
            probe.text_objects += 1;
            if length == extent {
                probe.exact_extent += 1;
            }
            Some(length)
        }
        Err(Ia2RangeError::Unsupported) => None,
        Err(error) => return Err(error),
    };
    if role == 0x2a {
        probe.edit_objects += 1;
        probe.last_edit_extent = length;
        if length == Some(extent) {
            let name = "Synthetic Firefox field";
            let actual = node.fixture_exact_name(name.encode_utf16().count(), current)?;
            if !actual.iter().copied().eq(name.encode_utf16()) {
                return Err(Ia2RangeError::Stale);
            }
            return Ok(Some(node));
        }
    }
    let count = node.child_count(current)?;
    for index in 0..count {
        let child = node.child_at(index, current)?;
        if let Some(field) = find_firefox_field(child, extent, depth + 1, probe, current)? {
            return Ok(Some(field));
        }
    }
    Ok(None)
}

/// Independent Firefox document discovery, with no DOM focus assumption,
/// OS input, existing profile or Chromium render window. The process
/// handle from launch is retained, including after launcher exit. Only
/// one independently verified direct owned browser child may replace it.
#[test]
#[ignore = "isolated owned Firefox provider discovery"]
fn native_firefox_bounded_document_range() -> Result<(), String> {
    let _fixture = FIXTURE_BROWSER_LOCK
        .lock()
        .map_err(|_| "previous owned fixture failed")?;
    let executable = ["ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(|base| PathBuf::from(base).join("Mozilla Firefox/firefox.exe"))
        .find(|path| path.is_file())
        .ok_or("Firefox not installed")?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "fixture clock unavailable")?
        .as_nanos();
    let title = format!("AllAloud-Firefox-IA2-{}-{nonce}", std::process::id());
    let directory = std::env::temp_dir().join(&title);
    std::fs::create_dir(&directory).map_err(|e| format!("fixture directory: {e}"))?;
    let mut browser = Browser {
        process: None,
        directory,
        cleanup_result: None,
    };
    let profile = browser.directory.join("profile");
    std::fs::create_dir(&profile).map_err(|e| format!("fixture profile: {e}"))?;
    std::fs::write(
        profile.join("user.js"),
        concat!(
            "user_pref(\"accessibility.force_disabled\", 0);\n",
            "user_pref(\"browser.aboutwelcome.enabled\", false);\n",
            "user_pref(\"browser.shell.checkDefaultBrowser\", false);\n",
            "user_pref(\"browser.startup.homepage_override.mstone\", \"ignore\");\n"
        ),
    )
    .map_err(|e| format!("fixture preferences: {e}"))?;
    let page = browser.directory.join("fixture.html");
    let text = "Synthetic Firefox e\u{301} 😀 range";
    std::fs::write(&page, format!(
        "<!doctype html><meta charset=utf-8><title>Isolated Firefox fixture loading</title><textarea aria-label='Synthetic Firefox field'>{text}</textarea><script>addEventListener('load',()=>{{document.title='{title}'}})</script>"
    )).map_err(|e| format!("fixture HTML: {e}"))?;
    let process = Command::new(&executable)
        .args(["-no-remote", "-new-instance", "-profile"])
        .arg(profile)
        .arg(page)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("owned Firefox start: {e}"))?;
    browser.process = Some(process);
    let units: Vec<u16> = title.encode_utf16().collect();
    let apartment = crate::com::Mta::enter().map_err(|e| format!("COM: {e}"))?;
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut owner: Option<FirefoxFixtureOwner> = None;
    let mut last_failure = None;
    let extent =
        i32::try_from(text.encode_utf16().count()).map_err(|e| format!("fixture extent: {e}"))?;
    let mut last_probe = FirefoxFieldProbe::default();
    let mut discovery = xa11y_windows::ia2::FixtureDocumentProbe::default();
    let mut original_root = None;
    let (window, field) = loop {
        if Instant::now() >= deadline {
            return Err(format!("Firefox field readiness timed out: owned_window={} root_seen={} expected_utf16={extent} discovery={discovery:?} probe={last_probe:?} last_failure={last_failure:?}", owner.is_some(), original_root.is_some()));
        }
        if owner.is_none() {
            owner = firefox_owner(
                browser.process.as_ref().ok_or("fixture launch missing")?,
                &executable,
                &units,
            )?;
        }
        if let Some(owned) = owner.as_ref() {
            if !owned.current() {
                return Err("original Firefox UI owner retired".into());
            }
            if let Some(window) = firefox_fixture_window(owned.pid, &units) {
                let current = || {
                    owned.current()
                        && firefox_fixture_window(owned.pid, &units) == Some(window)
                        && Instant::now() < deadline
                };
                match FixtureIa2Node::open_named_document_in_client(
                    window,
                    &units,
                    &mut discovery,
                    current,
                ) {
                    Ok(document) => {
                        // Setup can expose an unrelated transient document
                        // before Firefox publishes the requested private page.
                        // Establish identity only from its independently known
                        // exact native title. After establishment, loss or
                        // replacement is terminal, never a new setup attempt.
                        let identity = document.native_id();
                        if original_root.is_some_and(|previous| previous != identity) {
                            return Err(
                                "original Firefox document replaced during readiness".into()
                            );
                        }
                        let exact_title = match document.fixture_exact_name(units.len(), current) {
                            Ok(name) => name.iter().copied().eq(units.iter().copied()),
                            Err(
                                Ia2RangeError::InvalidBoundary
                                | Ia2RangeError::Unsupported
                                | Ia2RangeError::NativeFailure,
                            ) if original_root.is_none() => false,
                            Err(error) => {
                                return Err(format!("Firefox original document title: {error:?}"))
                            }
                        };
                        if !exact_title {
                            if original_root.is_some() {
                                return Err("original Firefox document title changed".into());
                            }
                            last_failure = Some(Ia2RangeError::Unsupported);
                            std::thread::sleep(Duration::from_millis(100));
                            continue;
                        }
                        original_root = Some(identity);
                        last_probe = FirefoxFieldProbe::default();
                        match find_firefox_field(document, extent, 0, &mut last_probe, &current) {
                            Ok(Some(field)) => break (window, field),
                            Ok(None) => last_failure = Some(Ia2RangeError::Unsupported),
                            Err(
                                error @ (Ia2RangeError::Unsupported | Ia2RangeError::NativeFailure),
                            ) => last_failure = Some(error),
                            Err(error) => {
                                return Err(format!(
                                    "Firefox field: {error:?}, probe={last_probe:?}"
                                ))
                            }
                        }
                    }
                    Err(error @ (Ia2RangeError::Unsupported | Ia2RangeError::NativeFailure)) => {
                        last_failure = Some(error)
                    }
                    Err(error) => return Err(format!("Firefox root: {error:?}")),
                }
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let owned = owner.as_ref().ok_or("original Firefox UI owner missing")?;
    let cancel = CancellationToken::new();
    let current = || {
        !cancel.is_cancelled()
            && owned.current()
            && firefox_fixture_window(owned.pid, &units) == Some(window)
            && Instant::now() < deadline
    };
    let reply = field
        .read_utf16_range(0, extent, current)
        .map_err(|e| format!("Firefox range: {e:?}"))?;
    assert!(reply.iter().copied().eq(text.encode_utf16()));
    let mut output = [0u8; 128];
    let measured = decode_fixture_utf8(&reply, &mut output, &cancel)
        .map_err(|e| format!("Firefox Unicode: {e:?}"))?;
    assert_eq!(output.get(..measured.utf8_bytes), Some(text.as_bytes()));
    drop(reply);
    let _ = cancel.cancel();
    assert!(matches!(
        field.text_extent(current),
        Err(Ia2RangeError::Stale)
    ));
    drop(field);
    drop(apartment);
    drop(owner);
    browser.close()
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
    #[cfg(feature = "native-preview-qualification")]
    pub foreground: &'a dyn Fn() -> bool,
    #[cfg(feature = "native-preview-qualification")]
    pub prepare_foreground: &'a dyn Fn() -> Result<(), String>,
    pub cancel: &'a CancellationToken,
    // The expected title is synthetic oracle data, not a native claim.
    pub expected_title: &'a str,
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
        if origin.expected_title.is_empty() {
            return Err("fixture title unavailable".into());
        }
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
    let mut body = String::new();
    for index in 0..STRUCTURAL_FIELDS {
        write!(&mut body,
            "<textarea aria-label='Synthetic field {index:04}' rows=1 cols=24>field-{index:04}</textarea>"
        ).map_err(|_| "fixture HTML construction")?;
    }
    with_owned_document_origin(&body, exercise)
}

/// Same original native fixture lifetime and reservation boundary for
/// small closed rich HTML documents. No second provider or scheduler.
pub(super) fn with_owned_document_origin(
    body: &str,
    exercise: impl FnOnce(OwnedStructureOrigin<'_>) -> Result<(), String>,
) -> Result<(), String> {
    with_owned_document_writer(
        |file| std::io::Write::write_all(file, body.as_bytes()),
        exercise,
    )
}

pub(super) fn with_owned_document_writer(
    body: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
    exercise: impl FnOnce(OwnedStructureOrigin<'_>) -> Result<(), String>,
) -> Result<(), String> {
    with_selected_document_writer(FixtureBrowser::Chrome, None, body, exercise)
}

pub(super) fn with_selected_document_origin(
    selection: FixtureBrowser,
    expected_children: usize,
    body: &str,
    exercise: impl FnOnce(OwnedStructureOrigin<'_>) -> Result<(), String>,
) -> Result<(), String> {
    with_selected_document_writer(
        selection,
        Some(expected_children),
        |file| std::io::Write::write_all(file, body.as_bytes()),
        exercise,
    )
}

pub(super) fn with_selected_document_writer(
    selection: FixtureBrowser,
    expected_children: Option<usize>,
    body: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
    exercise: impl FnOnce(OwnedStructureOrigin<'_>) -> Result<(), String>,
) -> Result<(), String> {
    with_selected_document_writer_while(selection, expected_children, &|| true, body, exercise)
}

/// Pre-pin cancellation only. Never substitute this predicate for the
/// original root, transfer credit or reading/retirement authority.
#[cfg(feature = "native-preview-qualification")]
pub(super) fn with_selected_document_origin_while(
    selection: FixtureBrowser,
    expected_children: usize,
    body: &str,
    preflight_current: &dyn Fn() -> bool,
    exercise: impl FnOnce(OwnedStructureOrigin<'_>) -> Result<(), String>,
) -> Result<(), String> {
    with_selected_document_writer_while(
        selection,
        Some(expected_children),
        preflight_current,
        |file| std::io::Write::write_all(file, body.as_bytes()),
        exercise,
    )
}

fn with_selected_document_writer_while(
    selection: FixtureBrowser,
    expected_children: Option<usize>,
    preflight_current: &dyn Fn() -> bool,
    body: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
    exercise: impl FnOnce(OwnedStructureOrigin<'_>) -> Result<(), String>,
) -> Result<(), String> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    let _fixture = FIXTURE_BROWSER_LOCK
        .lock()
        .map_err(|_| "previous owned fixture failed")?;
    // Only the explicit Edge rich fixture requires complete root metadata
    // before pinning. A positive nonzero count can describe a partially
    // exposed tree; never grant authority or fabricate missing children.
    let expected_edge_children = if selection == FixtureBrowser::Edge {
        let count = i32::try_from(expected_children.ok_or("Edge fixture extent absent")?)
            .map_err(|_| "Edge fixture extent overflow")?;
        if count <= 0 {
            return Err("Edge fixture extent must be positive".into());
        }
        Some(count)
    } else {
        None
    };
    if !preflight_current() {
        return Err("original native fixture retired before launch".into());
    }
    let (mut browser, pid, title) =
        launch_selected_browser_with(selection, preflight_current, body)?;
    let edge_owner = if selection == FixtureBrowser::Edge {
        let handle = HANDLE(
            browser
                .process
                .as_ref()
                .ok_or("owned Edge absent")?
                .as_raw_handle(),
        );
        Some((
            handle,
            fixture_creation(handle).ok_or("owned Edge creation lost")?,
        ))
    } else {
        None
    };
    let browser_current =
        || edge_owner.is_none_or(|(handle, creation)| owned_edge_current(handle, creation));
    let expected_title = String::from_utf16(&title).map_err(|e| format!("fixture title: {e}"))?;
    let apartment = crate::com::Mta::enter().map_err(|e| format!("COM: {e}"))?;
    let cancel = CancellationToken::new();
    let journal = Cell::new(1u64);
    let original = journal.get();
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut readiness_samples = 0u32;
    let mut first_count = None;
    let mut last_count = None;
    let mut max_count = None::<i32>;
    let (render, original_id) = loop {
        if !preflight_current() {
            return Err("original native fixture retired during readiness".into());
        }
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
            let current = || {
                preflight_current()
                    && browser_current()
                    && exact_render(pid, &title) == Some(render)
            };
            if let Ok(root) = FixtureIa2Node::open_render(render, current) {
                if let Ok(count) = root.child_count(current) {
                    readiness_samples = readiness_samples.saturating_add(1);
                    first_count.get_or_insert(count);
                    last_count = Some(count);
                    max_count = Some(max_count.map_or(count, |prior| prior.max(count)));
                    let ready =
                        expected_edge_children.map_or(count > 0, |expected| count == expected);
                    if ready
                        && preflight_current()
                        && (expected_edge_children.is_none() || current())
                    {
                        if let Some(expected) = expected_edge_children {
                            eprintln!("owned Edge complete root readiness: expected={expected} samples={readiness_samples} first={first_count:?} last={last_count:?} max={max_count:?}");
                        }
                        // Copy only the original numeric identity after
                        // complete native metadata; drop the readiness COM
                        // object before the original transfer reservation.
                        let original_id = root.native_id();
                        drop(root);
                        break (render, original_id);
                    }
                }
            }
        }
        if Instant::now() >= deadline {
            if let Some(expected) = expected_edge_children {
                return Err(format!("owned Edge complete root readiness unestablished: expected={expected} samples={readiness_samples} first={first_count:?} last={last_count:?} max={max_count:?}"));
            }
            return Err("native structural fixture readiness timed out".to_owned());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    if !preflight_current() {
        return Err("original native fixture retired before root pin".into());
    }
    let first_origin_refusal = Cell::new(false);
    let current = || {
        let reason = if !browser_current() {
            "original-browser-process"
        } else if exact_render(pid, &title) != Some(render) {
            "original-render"
        } else if cancel.is_cancelled() {
            "original-cancel"
        } else if journal.get() != original {
            "original-journal"
        } else {
            return true;
        };
        if !first_origin_refusal.replace(true) {
            eprintln!("DOC-P01 original native origin refusal: {reason}");
        }
        false
    };
    let open = |reservation_current: &dyn Fn() -> bool| {
        let valid = || current() && reservation_current();
        if !valid() {
            return Err(Ia2RangeError::Stale);
        }
        let root = FixtureIa2Node::open_render(render, valid)?;
        // No rebinding to a different root on the same render HWND.
        if root.native_id() != original_id {
            if !first_origin_refusal.replace(true) {
                eprintln!("DOC-P01 original native origin refusal: root-identity");
            }
            return Err(Ia2RangeError::Stale);
        }
        if !valid() {
            return Err(Ia2RangeError::Stale);
        }
        Ok(root)
    };
    #[cfg(feature = "native-preview-qualification")]
    use windows::Win32::UI::WindowsAndMessaging::{
        GetAncestor, GetForegroundWindow, SetForegroundWindow, GA_ROOT,
    };
    // SAFETY: read-only root query on the original pinned render window.
    #[cfg(feature = "native-preview-qualification")]
    let original_top = unsafe { GetAncestor(render, GA_ROOT) };
    #[cfg(feature = "native-preview-qualification")]
    let exact_original_window = || {
        current()
            && !original_top.is_invalid()
            && exact_top(pid, &title) == Some(original_top)
            && unsafe { GetAncestor(render, GA_ROOT) } == original_top
            && unsafe { IsWindowVisible(original_top) }.as_bool()
    };
    #[cfg(feature = "native-preview-qualification")]
    let foreground = || exact_original_window() && unsafe { GetForegroundWindow() } == original_top;
    #[cfg(feature = "native-preview-qualification")]
    let preflight_used = Cell::new(false);
    #[cfg(feature = "native-preview-qualification")]
    let prepare_foreground = || {
        let valid = || preflight_current() && exact_original_window();
        establish_fixture_foreground(
            &preflight_used,
            &valid,
            &foreground,
            || {
                if !valid() {
                    return false;
                }
                // SAFETY: one supported activation request to the revalidated
                // original private window. No substitute or input injection.
                unsafe { SetForegroundWindow(original_top) }.as_bool()
            },
            || {
                // Bounded pre-admission observation, not a lease extension.
                let deadline = Instant::now() + Duration::from_millis(500);
                while valid() {
                    if foreground() {
                        return true;
                    }
                    if Instant::now() >= deadline {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                false
            },
        )
    };
    let result = exercise(OwnedStructureOrigin {
        current: &current,
        #[cfg(feature = "native-preview-qualification")]
        foreground: &foreground,
        #[cfg(feature = "native-preview-qualification")]
        prepare_foreground: &prepare_foreground,
        cancel: &cancel,
        expected_title: &expected_title,
        open: &open,
    });
    eprintln!("original native browser finalization begin");
    drop(apartment);
    let cleanup = browser.close();
    eprintln!(
        "original native browser finalization completed: success={}",
        cleanup.is_ok()
    );
    result.and(cleanup)
}

/// An activation API result alone is never a foreground witness.
#[cfg(feature = "native-preview-qualification")]
fn establish_fixture_foreground(
    used: &Cell<bool>,
    current: &dyn Fn() -> bool,
    foreground: &dyn Fn() -> bool,
    request: impl FnOnce() -> bool,
    observe_after_request: impl FnOnce() -> bool,
) -> Result<(), String> {
    if used.replace(true) {
        return Err("original foreground preparation already consumed".into());
    }
    if !current() {
        return Err("original foreground preflight identity lost".into());
    }
    if foreground() {
        eprintln!("owned foreground preflight: original already foreground");
        return Ok(());
    }
    if !current() {
        return Err("original foreground preflight identity lost before request".into());
    }
    let requested = request();
    let observed = observe_after_request();
    let verified = observed && current() && foreground();
    eprintln!("owned foreground preflight: activation_return={requested} independently_verified={verified}");
    if !verified {
        return Err("original foreground activation unestablished before native admission".into());
    }
    Ok(())
}

#[cfg(all(test, feature = "native-preview-qualification"))]
mod fixture_foreground_tests {
    use super::*;

    #[test]
    fn fixture_foreground_already_current_and_consumed_never_request() {
        let used = Cell::new(false);
        let requests = Cell::new(0);
        let request = || {
            requests.set(requests.get() + 1);
            false
        };
        assert!(establish_fixture_foreground(&used, &|| true, &|| true, request, || false).is_ok());
        assert!(
            establish_fixture_foreground(&used, &|| true, &|| false, request, || false).is_err()
        );
        assert_eq!(requests.get(), 0);
    }

    #[test]
    fn fixture_foreground_stale_identity_never_requests() {
        let requests = Cell::new(0);
        assert!(establish_fixture_foreground(
            &Cell::new(false),
            &|| false,
            &|| false,
            || {
                requests.set(1);
                true
            },
            || true
        )
        .is_err());
        assert_eq!(requests.get(), 0);
    }

    #[test]
    fn fixture_foreground_request_requires_independent_exact_observation() {
        for (returned, observed) in [(true, false), (false, true), (true, true), (false, false)] {
            let foreground = Cell::new(false);
            let requests = Cell::new(0);
            let used = Cell::new(false);
            let request = || {
                requests.set(requests.get() + 1);
                returned
            };
            let result = establish_fixture_foreground(
                &used,
                &|| true,
                &|| foreground.get(),
                request,
                || {
                    foreground.set(observed);
                    observed
                },
            );
            assert_eq!(result.is_ok(), observed);
            foreground.set(false);
            assert!(
                establish_fixture_foreground(&used, &|| true, &|| false, request, || false)
                    .is_err()
            );
            assert_eq!(requests.get(), 1);
        }
    }

    #[test]
    fn fixture_foreground_identity_lost_during_request_never_grants_authority() {
        let current = Cell::new(true);
        let foreground = Cell::new(false);
        assert!(establish_fixture_foreground(
            &Cell::new(false),
            &|| current.get(),
            &|| foreground.get(),
            || {
                current.set(false);
                true
            },
            || {
                foreground.set(true);
                true
            },
        )
        .is_err());
    }
}

#[test]
fn fixture_browser_auxiliary_temp_is_private_and_removed() -> Result<(), String> {
    let directory = std::env::temp_dir().join(format!(
        "AllAloud-private-browser-temp-test-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos()
    ));
    std::fs::create_dir(&directory).map_err(|e| e.to_string())?;
    let mut browser = Browser {
        process: None,
        directory,
        cleanup_result: None,
    };
    let original_temp = std::env::var_os("TEMP");
    let original_tmp = std::env::var_os("TMP");
    let mut command = Command::new("unused-fixture-executable");
    configure_private_chromium(&mut command, &browser.directory)?;
    let arguments: Vec<_> = command.get_args().collect();
    for required in [
        "--disable-background-networking",
        "--disable-component-update",
        "--component-updater=disable-background-downloads",
        "--force-renderer-accessibility",
    ] {
        assert_eq!(
            arguments
                .iter()
                .filter(|arg| **arg == std::ffi::OsStr::new(required))
                .count(),
            1
        );
    }
    let expected_profile = format!(
        "--user-data-dir={}",
        browser.directory.join("profile").display()
    );
    assert!(arguments
        .iter()
        .any(|arg| *arg == std::ffi::OsStr::new(&expected_profile)));
    let private = browser.directory.join("temp");
    assert!(private.is_dir());
    for key in ["TEMP", "TMP"] {
        assert_eq!(
            command
                .get_envs()
                .find_map(|(name, value)| (name == key).then_some(value))
                .flatten(),
            Some(private.as_os_str())
        );
    }
    // A database and auxiliary directory represent the actual Edge leak shape.
    std::fs::create_dir(private.join("auxiliary")).map_err(|e| e.to_string())?;
    std::fs::write(private.join("fixture.db-wal"), b"synthetic").map_err(|e| e.to_string())?;
    assert_eq!(std::env::var_os("TEMP"), original_temp);
    assert_eq!(std::env::var_os("TMP"), original_tmp);
    browser.close()?;
    assert!(!browser.directory.exists());
    // A successful or failed explicit close is sticky: the original
    // directory must not be removed again if a new object takes its name.
    std::fs::create_dir(&browser.directory).map_err(|e| e.to_string())?;
    std::fs::write(browser.directory.join("new-marker"), b"new").map_err(|e| e.to_string())?;
    browser.close()?;
    assert!(browser.directory.join("new-marker").is_file());
    browser.cleanup_result = Some(Err("controlled original cleanup failure".into()));
    assert_eq!(
        browser.close(),
        Err("controlled original cleanup failure".into())
    );
    assert!(browser.directory.join("new-marker").is_file());
    let recreated = browser.directory.clone();
    drop(browser);
    assert!(recreated.join("new-marker").is_file());
    std::fs::remove_dir_all(recreated).map_err(|e| e.to_string())?;
    Ok(())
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
