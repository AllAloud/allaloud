//! One AllAloud per desktop, and the pipe through which a running AllAloud is asked to quit
//! (`docs/references/startup-and-secure-screens-proposal.md`, §5.6).
//!
//! - **The lock** is a mutex named `Local\AllAloud-<desktop>`: `Local\` scopes it to the session
//!   and the name to the desktop, so that the user's copy and the secure desktop's can run
//!   at once, as Windows requires of an assistive technology that stays running across
//!   desktop switches. It is held by a thread of its own, since a mutex belongs to the thread
//!   that took it.
//! - **The control pipe** is `\\.\pipe\allaloud-<session>-<desktop>`, open only to the session's
//!   user, SYSTEM and Administrators, and only from this machine. It carries one line each way
//!   (`crates/allaloud/src/control.rs` says which), where NVDA posts `WM_QUIT` to a window that
//!   any process can find.
//!
//! Off Windows the lock is always taken and no pipe is served (one desktop, no installer
//! yet); macOS will bring its own.

use std::time::Duration;

/// A desktop's name as it may stand in an object's name: letters, digits, `-` and `_`.
fn object_part(desktop: &str) -> String {
    desktop
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// The lock's name for a desktop.
pub fn lock_name(desktop: &str) -> String {
    format!(r"Local\AllAloud-{}", object_part(desktop))
}

/// The control pipe's name for a session's desktop.
pub fn pipe_name(session: u32, desktop: &str) -> String {
    format!(r"\\.\pipe\allaloud-{session}-{}", object_part(desktop))
}

/// A separate session-local, per-desktop emergency endpoint. This never names
/// or opens a PID and does not depend on the ordinary control-pipe thread.
pub fn stop_event_name(desktop: &str) -> String {
    format!(r"Local\AllAloud-stop-{}", object_part(desktop))
}

/// Owns the emergency waiter until orderly retirement. The stop callback must
/// be nonblocking (only disable interception and request exit). If orderly
/// retirement does not arrive during the grace period, the timeout callback
/// runs on that independent waiter; the application supplies self-exit only.
pub struct EmergencyStop {
    cancel: windows_impl::CancelEvent,
    waiter: Option<std::thread::JoinHandle<()>>,
}

impl EmergencyStop {
    pub fn start(
        name: &str,
        grace: Duration,
        on_stop: impl FnOnce() + Send + 'static,
        on_timeout: impl FnOnce() + Send + 'static,
    ) -> Result<Self, String> {
        let (cancel, waiter) = windows_impl::serve_stop(name, grace, on_stop, on_timeout)?;
        Ok(Self {
            cancel,
            waiter: Some(waiter),
        })
    }
}

impl Drop for EmergencyStop {
    fn drop(&mut self) {
        self.cancel.signal();
        if let Some(waiter) = self.waiter.take() {
            crate::join_within(waiter, Duration::from_secs(2));
        }
    }
}

/// Signal only the current endpoint, never a process from a pipe reply.
pub fn signal_stop(name: &str) -> Result<(), String> {
    windows_impl::signal_stop(name)
}

/// The prefix every AllAloud control pipe's name starts with, after `\\.\pipe\`.
pub const PIPE_PREFIX: &str = "allaloud-";

/// The lock, held until dropped.
pub struct InstanceLock {
    release: Option<std::sync::mpsc::Sender<()>>,
    holder: Option<std::thread::JoinHandle<()>>,
}

impl InstanceLock {
    /// Takes the lock named `name`, waiting up to `wait` for a copy that is exiting to let it
    /// go; `None` when another copy keeps it. A copy that ended without letting it go (it
    /// was killed) left it abandoned, and it is taken.
    pub fn acquire(name: &str, wait: Duration) -> Option<Self> {
        windows_impl::acquire(name, wait)
    }

    /// Lets the lock go now (dropping it does the same).
    pub fn release(mut self) {
        self.let_go();
    }

    fn let_go(&mut self) {
        if let Some(release) = self.release.take() {
            let _ = release.send(());
        }
        if let Some(holder) = self.holder.take() {
            let _ = holder.join();
        }
    }
}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        self.let_go();
    }
}

/// Answers a control request: the reply to send back.
pub type Answer = Box<dyn Fn(&str) -> String + Send>;

/// The control pipe, served from a thread of its own for as long as the process runs.
pub struct ControlServer {
    _thread: Option<std::thread::JoinHandle<()>>,
}

impl ControlServer {
    /// Serves the pipe `name`, each request answered by `answer`. Fails when another process
    /// already serves a pipe of that name.
    pub fn start(name: &str, answer: Answer) -> Result<Self, String> {
        windows_impl::serve(name, answer).map(|thread| Self {
            _thread: Some(thread),
        })
    }
}

/// Sends one request to the pipe `name` and returns the reply; an error when nothing serves
/// it (no copy runs there) or it did not answer within `timeout`.
pub fn request(name: &str, request: &str, timeout: Duration) -> Result<String, String> {
    windows_impl::request(name, request, timeout)
}

/// Every AllAloud control pipe on the machine, by full name: the installer asks each to quit.
pub fn all_pipes() -> Vec<String> {
    windows_impl::all_pipes()
}

mod windows_impl {
    use super::{Answer, InstanceLock, PIPE_PREFIX};
    use std::time::Duration;
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, LocalFree, SetLastError, ERROR_ALREADY_EXISTS,
        ERROR_PIPE_CONNECTED, ERROR_SUCCESS, HANDLE, HLOCAL, WAIT_ABANDONED, WAIT_OBJECT_0,
    };
    use windows::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
    use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
    use windows::Win32::Storage::FileSystem::{
        FindClose, FindFirstFileW, FindNextFileW, FlushFileBuffers, ReadFile, WriteFile,
        FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, WIN32_FIND_DATAW,
    };
    use windows::Win32::System::Pipes::{
        CallNamedPipeW, ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe,
        PIPE_READMODE_MESSAGE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_MESSAGE, PIPE_WAIT,
    };
    use windows::Win32::System::Threading::{
        CreateEventW, CreateMutexW, OpenEventW, ReleaseMutex, SetEvent, WaitForMultipleObjects,
        WaitForSingleObject, EVENT_MODIFY_STATE, INFINITE,
    };

    /// The longest request or reply.
    const MESSAGE: usize = 1024;

    pub(super) fn acquire(name: &str, wait: Duration) -> Option<InstanceLock> {
        let name = name.to_owned();
        let (taken_tx, taken_rx) = std::sync::mpsc::channel::<bool>();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let wait_ms = u32::try_from(wait.as_millis()).unwrap_or(u32::MAX);
        let holder = std::thread::Builder::new()
            .name("allaloud-instance".to_owned())
            .spawn(move || {
                let wide = HSTRING::from(name.as_str());
                // SAFETY: a named mutex, not taken at creation; closed below.
                let Ok(mutex) = (unsafe { CreateMutexW(None, false, PCWSTR(wide.as_ptr())) })
                else {
                    let _ = taken_tx.send(false);
                    return;
                };
                // SAFETY: the mutex created above.
                let waited = unsafe { WaitForSingleObject(mutex, wait_ms) };
                let taken = waited == WAIT_OBJECT_0 || waited == WAIT_ABANDONED;
                let _ = taken_tx.send(taken);
                if taken {
                    // Held until the lock is let go, or the process ends.
                    let _ = release_rx.recv();
                    // SAFETY: this thread took the mutex.
                    let _ = unsafe { ReleaseMutex(mutex) };
                }
                // SAFETY: the handle created above.
                let _ = unsafe { CloseHandle(mutex) };
            })
            .ok()?;
        if taken_rx.recv().unwrap_or(false) {
            Some(InstanceLock {
                release: Some(release_tx),
                holder: Some(holder),
            })
        } else {
            let _ = holder.join();
            None
        }
    }

    /// The pipe's security: the session's user, SYSTEM and Administrators, nobody else.
    fn security_descriptor() -> Result<PSECURITY_DESCRIPTOR, String> {
        let user = crate::elevation::current()
            .sid
            .map(|sid| format!("(A;;GA;;;{sid})"))
            .ok_or("Cannot identify current user for control endpoint security.")?;
        let sddl = HSTRING::from(format!("D:P(A;;GA;;;SY)(A;;GA;;;BA){user}"));
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: a valid SDDL string; the descriptor is freed with LocalFree by the caller.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(sddl.as_ptr()),
                1,
                &mut descriptor,
                None,
            )
        }
        .map_err(|e| format!("the control pipe's security: {e}"))?;
        Ok(descriptor)
    }

    /// A private, unnamed, non-inheritable event shared only between the
    /// supervisor lease and waiter. Unlike a polling thread, waiting on this
    /// event and the named stop event does not wake periodically at idle.
    #[derive(Clone)]
    pub(super) struct CancelEvent(std::sync::Arc<OwnedEvent>);

    struct OwnedEvent(HANDLE);

    // SAFETY: the handle is to a kernel event. Concurrent wait/signal on
    // the same event is supported; Arc prevents closure while waiting.
    unsafe impl Send for OwnedEvent {}
    unsafe impl Sync for OwnedEvent {}

    impl Drop for OwnedEvent {
        fn drop(&mut self) {
            // SAFETY: uniquely owned event, no outstanding waiter after last Arc.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    impl CancelEvent {
        fn new() -> Result<Self, String> {
            // SAFETY: no named object or inheritable security attributes.
            let event = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }
                .map_err(|e| e.to_string())?;
            Ok(Self(std::sync::Arc::new(OwnedEvent(event))))
        }

        pub(super) fn signal(&self) {
            // SAFETY: owned event kept alive by both participants.
            let _ = unsafe { SetEvent(self.0 .0) };
        }

        fn handle(&self) -> HANDLE {
            self.0 .0
        }
    }

    pub(super) fn serve_stop(
        name: &str,
        grace: Duration,
        on_stop: impl FnOnce() + Send + 'static,
        on_timeout: impl FnOnce() + Send + 'static,
    ) -> Result<(CancelEvent, std::thread::JoinHandle<()>), String> {
        let name = HSTRING::from(name);
        let descriptor = security_descriptor()?;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: u32::try_from(std::mem::size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(0),
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        // SAFETY: clear only this thread's last-error slot. The valid descriptor
        // and name are retained through the call. An old error must not be
        // mistaken for the existing-event disposition of this creation.
        let created = unsafe {
            SetLastError(ERROR_SUCCESS);
            CreateEventW(Some(&attributes), true, false, PCWSTR(name.as_ptr()))
        };
        // The last error must be sampled before any other Win32 call.
        let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let _ = unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
        let event = PipeHandle(created.map_err(|e| e.to_string())?);
        if already {
            return Err("emergency stop event already exists".into());
        }
        let cancel = CancelEvent::new()?;
        let cancelled = cancel.clone();
        let grace_ms = u32::try_from(grace.as_millis())
            .unwrap_or(u32::MAX - 1)
            .min(u32::MAX - 1);
        let waiter = std::thread::Builder::new()
            .name("allaloud-emergency-stop".into())
            .spawn(move || {
                // SAFETY: both handles remain live until this waiter exits.
                // Cancellation is first so simultaneous ordinary retirement
                // and a stop request cannot arm a watchdog for a retiring reader.
                let wait = unsafe {
                    WaitForMultipleObjects(&[cancelled.handle(), event.handle()], false, INFINITE)
                };
                if wait == WAIT_OBJECT_0 {
                    return;
                }
                // Also fail open on unexpected loss of the stop endpoint.
                on_stop();
                // SAFETY: the cancel event remains valid. Timeout or unexpected
                // wait failure cannot silently leave a stalled reader running.
                if unsafe { WaitForSingleObject(cancelled.handle(), grace_ms) } != WAIT_OBJECT_0 {
                    on_timeout();
                }
            })
            .map_err(|e| e.to_string())?;
        Ok((cancel, waiter))
    }

    pub(super) fn signal_stop(name: &str) -> Result<(), String> {
        let name = HSTRING::from(name);
        // SAFETY: valid name, requesting only the right to signal.
        let event = PipeHandle(
            unsafe { OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(name.as_ptr())) }
                .map_err(|e| e.to_string())?,
        );
        // SAFETY: the owned event handle was opened with EVENT_MODIFY_STATE.
        unsafe { SetEvent(event.handle()) }.map_err(|e| e.to_string())
    }

    fn create(name: &HSTRING, first: bool) -> Result<HANDLE, String> {
        let descriptor = security_descriptor()?;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: u32::try_from(std::mem::size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(0),
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        let open_mode = if first {
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE
        } else {
            PIPE_ACCESS_DUPLEX
        };
        let size = u32::try_from(MESSAGE).unwrap_or(1024);
        // SAFETY: a valid name and security attributes, alive for the call.
        let pipe = unsafe {
            CreateNamedPipeW(
                PCWSTR(name.as_ptr()),
                open_mode,
                PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                size,
                size,
                0,
                Some(&attributes),
            )
        };
        // SAFETY: frees the descriptor ConvertStringSecurityDescriptor allocated.
        let _ = unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
        if pipe.is_invalid() {
            // SAFETY: the error of the call just made.
            let error = unsafe { GetLastError() };
            return Err(format!(
                "the control pipe: {}",
                windows::core::Error::from(error)
            ));
        }
        Ok(pipe)
    }

    /// The pipe's handle, moved to the thread that serves it and used there only.
    struct PipeHandle(HANDLE);

    // SAFETY: a kernel handle, usable from any thread; only the serving thread uses it.
    unsafe impl Send for PipeHandle {}

    impl Drop for PipeHandle {
        fn drop(&mut self) {
            // SAFETY: uniquely owned kernel handle, closed exactly once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    impl PipeHandle {
        fn handle(&self) -> HANDLE {
            self.0
        }
    }

    pub(super) fn serve(name: &str, answer: Answer) -> Result<std::thread::JoinHandle<()>, String> {
        let wide = HSTRING::from(name);
        // Made here, so that a pipe someone else holds is an error for the caller.
        let first = PipeHandle(create(&wide, true)?);
        let pipe_name = name.to_owned();
        std::thread::Builder::new()
            .name("allaloud-control".to_owned())
            .spawn(move || {
                let pipe = first.handle();
                loop {
                    // SAFETY: the pipe created above; a client that came first is connected.
                    let connected = unsafe { ConnectNamedPipe(pipe, None) };
                    let connected = connected.is_ok()
                        // SAFETY: the error of the call just made.
                        || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
                    if connected {
                        let mut buffer = [0u8; MESSAGE];
                        let mut read = 0u32;
                        // SAFETY: a buffer of MESSAGE bytes.
                        let request =
                            unsafe { ReadFile(pipe, Some(&mut buffer), Some(&mut read), None) }
                                .ok()
                                .and_then(|()| buffer.get(..usize::try_from(read).ok()?))
                                .map(|bytes| String::from_utf8_lossy(bytes).trim().to_owned());
                        if let Some(request) = request {
                            let reply = answer(&request);
                            let mut written = 0u32;
                            // SAFETY: the reply's bytes, alive for the call.
                            let _ = unsafe {
                                WriteFile(pipe, Some(reply.as_bytes()), Some(&mut written), None)
                            };
                            // SAFETY: the connected pipe.
                            let _ = unsafe { FlushFileBuffers(pipe) };
                        }
                    }
                    // SAFETY: the pipe, connected or not.
                    let _ = unsafe { DisconnectNamedPipe(pipe) };
                    if !connected {
                        tracing::warn!(pipe = %pipe_name, "control pipe: no client connected");
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            })
            .map_err(|e| format!("the control pipe's thread: {e}"))
    }

    pub(super) fn request(name: &str, request: &str, timeout: Duration) -> Result<String, String> {
        let wide = HSTRING::from(name);
        let mut reply = [0u8; MESSAGE];
        let mut read = 0u32;
        let timeout_ms = u32::try_from(timeout.as_millis())
            .unwrap_or(u32::MAX)
            .max(1);
        let size = u32::try_from(request.len()).map_err(|e| e.to_string())?;
        // SAFETY: the request's bytes and a reply buffer of MESSAGE bytes, alive for the call.
        let called = unsafe {
            CallNamedPipeW(
                PCWSTR(wide.as_ptr()),
                Some(request.as_ptr().cast()),
                size,
                Some(reply.as_mut_ptr().cast()),
                u32::try_from(MESSAGE).unwrap_or(1024),
                &mut read,
                timeout_ms,
            )
        };
        if !called.as_bool() {
            // SAFETY: the error of the call just made.
            let error = unsafe { GetLastError() };
            return Err(format!("{name}: {}", windows::core::Error::from(error)));
        }
        let bytes = reply
            .get(..usize::try_from(read).map_err(|e| e.to_string())?)
            .unwrap_or_default();
        Ok(String::from_utf8_lossy(bytes).trim().to_owned())
    }

    pub(super) fn all_pipes() -> Vec<String> {
        let pattern = HSTRING::from(r"\\.\pipe\*");
        let mut data = WIN32_FIND_DATAW::default();
        // SAFETY: a valid pattern and out-pointer; the search is closed below.
        let Ok(search) = (unsafe { FindFirstFileW(PCWSTR(pattern.as_ptr()), &mut data) }) else {
            return Vec::new();
        };
        let mut pipes = Vec::new();
        loop {
            let len = data
                .cFileName
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(data.cFileName.len());
            let name = String::from_utf16_lossy(data.cFileName.get(..len).unwrap_or_default());
            if name
                .get(..PIPE_PREFIX.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(PIPE_PREFIX))
            {
                pipes.push(format!(r"\\.\pipe\{name}"));
            }
            // SAFETY: the open search and the out-pointer.
            if unsafe { FindNextFileW(search, &mut data) }.is_err() {
                break;
            }
        }
        // SAFETY: the search opened above.
        let _ = unsafe { FindClose(search) };
        pipes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_carry_the_desktop_and_the_session() {
        assert_eq!(lock_name("Default"), r"Local\AllAloud-Default");
        assert_eq!(lock_name("Winlogon"), r"Local\AllAloud-Winlogon");
        assert_eq!(pipe_name(1, "Default"), r"\\.\pipe\allaloud-1-Default");
        // Nothing of a desktop's name can reach outside the object's namespace.
        assert_eq!(lock_name(r"..\Global\x y"), r"Local\AllAloud-___Global_x_y");
    }

    /// A second copy cannot take a lock the first holds; once it is let go, it can.
    #[test]
    fn one_copy_holds_the_lock_at_a_time() {
        let name = format!(r"Local\AllAloud-test-{}-lock", std::process::id());
        let first = InstanceLock::acquire(&name, Duration::from_millis(10));
        assert!(first.is_some());
        assert!(InstanceLock::acquire(&name, Duration::from_millis(50)).is_none());
        if let Some(first) = first {
            first.release();
        }
        assert!(InstanceLock::acquire(&name, Duration::from_millis(50)).is_some());
    }

    #[test]
    fn emergency_signal_is_independent_and_duplicate_owner_rejected() {
        let name = format!(r"Local\AllAloud-test-{}-stop", std::process::id());
        let (stop_tx, stop_rx) = std::sync::mpsc::channel();
        let (timeout_tx, timeout_rx) = std::sync::mpsc::channel();
        let stop = EmergencyStop::start(
            &name,
            Duration::from_secs(3),
            move || {
                let _ = stop_tx.send(());
            },
            move || {
                let _ = timeout_tx.send(());
            },
        );
        assert!(stop.is_ok());
        assert!(EmergencyStop::start(&name, Duration::from_secs(1), || {}, || {}).is_err());
        assert!(signal_stop(&name).is_ok());
        assert_eq!(stop_rx.recv_timeout(Duration::from_secs(2)), Ok(()));
        drop(stop);
        assert!(timeout_rx.try_recv().is_err());
        assert!(signal_stop(&name).is_err());
        assert!(EmergencyStop::start(&name, Duration::from_secs(1), || {}, || {}).is_ok());
    }

    #[test]
    fn ordinary_retirement_never_signals_stop_or_timeout() {
        let name = format!(r"Local\AllAloud-test-{}-retire", std::process::id());
        let (stop_tx, stop_rx) = std::sync::mpsc::channel();
        let timeout_tx = stop_tx.clone();
        let stop = EmergencyStop::start(
            &name,
            Duration::from_millis(100),
            move || {
                let _ = stop_tx.send(());
            },
            move || {
                let _ = timeout_tx.send(());
            },
        );
        assert!(stop.is_ok());
        drop(stop);
        assert!(stop_rx.try_recv().is_err());
        assert!(signal_stop(&name).is_err());
    }

    #[test]
    fn emergency_watchdog_runs_even_if_no_reader_retires() {
        let name = format!(r"Local\AllAloud-test-{}-timeout", std::process::id());
        let (tx, rx) = std::sync::mpsc::channel();
        let stop_tx = tx.clone();
        let stop = EmergencyStop::start(
            &name,
            Duration::from_millis(50),
            move || {
                let _ = stop_tx.send("stop");
            },
            move || {
                let _ = tx.send("timeout");
            },
        );
        assert!(stop.is_ok());
        assert!(signal_stop(&name).is_ok());
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)), Ok("stop"));
        assert_eq!(rx.recv_timeout(Duration::from_secs(2)), Ok("timeout"));
        drop(stop);
        assert!(signal_stop(&name).is_err());
    }

    // This fixture can terminate only its own independently spawned test
    // process. It never starts the reader, hooks, speech or accessibility APIs.
    #[test]
    fn emergency_self_exit_child_fixture() -> Result<(), &'static str> {
        let Ok(name) = std::env::var("ALLALOUD_TEST_SELF_EXIT_EVENT") else {
            return Ok(());
        };
        assert!(name.starts_with(r"Local\AllAloud-test-"));
        let stop = EmergencyStop::start(
            &name,
            Duration::from_millis(50),
            || {},
            crate::process::emergency_terminate_self,
        );
        assert!(stop.is_ok());
        // If the watchdog fails, exit via the test result, not an unbounded hang.
        std::thread::sleep(Duration::from_secs(8));
        drop(stop);
        Err("test child watchdog did not fire")
    }

    #[test]
    fn emergency_watchdog_can_exit_only_its_stalled_child() {
        let name = format!(r"Local\AllAloud-test-{}-self-exit", std::process::id());
        let child = std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe)
                .arg("--exact")
                .arg("instance::tests::emergency_self_exit_child_fixture")
                .env("ALLALOUD_TEST_SELF_EXIT_EVENT", &name)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
        });
        assert!(child.is_ok());
        let Ok(mut child) = child else {
            return;
        };
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let mut signalled = false;
        while std::time::Instant::now() < deadline {
            if signal_stop(&name).is_ok() {
                signalled = true;
                break;
            }
            if child.try_wait().is_ok_and(|status| status.is_some()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let mut status = None;
        while std::time::Instant::now() < deadline {
            if let Ok(Some(exited)) = child.try_wait() {
                status = Some(exited);
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if status.is_none() {
            // This is the owned test child, never a PID resolved from a reply.
            let _ = child.kill();
            let _ = child.wait();
        }
        assert!(signalled, "test emergency event was never reachable");
        assert_eq!(status.and_then(|s| s.code()), Some(1));
        assert!(signal_stop(&name).is_err());
    }

    /// A request reaches the server and its reply comes back; a pipe nobody serves is an
    /// error, as is serving a pipe twice.
    #[test]
    fn the_control_pipe_answers_one_line() {
        let name = format!(r"\\.\pipe\allaloud-test-{}-pipe", std::process::id());
        let server = ControlServer::start(&name, Box::new(|request| format!("you said {request}")));
        assert!(server.is_ok(), "{:?}", server.err());
        assert_eq!(
            request(&name, "ping\n", Duration::from_secs(2))
                .ok()
                .as_deref(),
            Some("you said ping")
        );
        assert_eq!(
            request(&name, "status", Duration::from_secs(2))
                .ok()
                .as_deref(),
            Some("you said status")
        );
        assert!(ControlServer::start(&name, Box::new(|_| String::new())).is_err());
        assert!(all_pipes().contains(&name), "{:?}", all_pipes());
        let nobody = format!(r"\\.\pipe\allaloud-test-{}-none", std::process::id());
        assert!(request(&nobody, "ping", Duration::from_millis(50)).is_err());
    }
}
