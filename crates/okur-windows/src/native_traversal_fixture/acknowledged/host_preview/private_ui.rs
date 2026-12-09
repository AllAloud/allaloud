//! Only the private supervised preview may use this spawner. The helper
//! cannot receive any UI requests until the independently retained
//! original child handle has been acknowledged by the sealed observer.
use okur_runtime::ui_host::{UiProcess, UiSpawner};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    os::windows::io::AsRawHandle,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{FILETIME, HANDLE},
    System::Threading::GetProcessTimes,
};

pub(super) struct PrivateUiSpawner {
    evidence: PathBuf,
    spawned: AtomicBool,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
struct Identity {
    pid: u32,
    reader_pid: u32,
    creation_filetime: String,
}

#[derive(Deserialize)]
struct Ready {
    #[serde(flatten)]
    identity: Identity,
    retained_original_handle: bool,
}

fn creation(child: &Child) -> Option<u64> {
    let (mut created, mut exit, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: borrowed live original Child handle; no PID reopen or memory access.
    unsafe {
        GetProcessTimes(
            HANDLE(child.as_raw_handle()),
            &mut created,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    }
    .ok()?;
    Some((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
}

fn ordinary(path: &Path, directory: bool) -> bool {
    use std::os::windows::fs::MetadataExt;
    fs::symlink_metadata(path).is_ok_and(|m| {
        m.file_attributes() & 0x400 == 0 && if directory { m.is_dir() } else { m.is_file() }
    })
}

impl PrivateUiSpawner {
    pub(super) fn new(settings: &Path) -> Result<Self, String> {
        let evidence = std::env::current_dir().map_err(|e| e.to_string())?;
        if settings != evidence.join("preview-settings")
            || !ordinary(&evidence, true)
            || !ordinary(&evidence.join("observer-ready.json"), false)
            || evidence.join("ui-launch.json").exists()
            || evidence.join("ui-ready.json").exists()
        {
            return Err("private preview requires the original sealed evidence slot".into());
        }
        Ok(Self {
            evidence,
            spawned: AtomicBool::new(false),
        })
    }

    fn acknowledge(&self, child: &mut Child) -> Option<()> {
        let identity = Identity {
            pid: child.id(),
            reader_pid: std::process::id(),
            creation_filetime: creation(child)?.to_string(),
        };
        let partial = self.evidence.join("ui-launch.json.partial");
        let final_path = self.evidence.join("ui-launch.json");
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&partial)
            .ok()?;
        file.write_all(&serde_json::to_vec(&identity).ok()?).ok()?;
        drop(file);
        fs::rename(&partial, &final_path).ok()?;
        let ready_path = self.evidence.join("ui-ready.json");
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if child.try_wait().ok()?.is_some() || Instant::now() >= deadline {
                return None;
            }
            if ready_path.exists() {
                if !ordinary(&ready_path, false) {
                    return None;
                }
                let mut bytes = Vec::new();
                fs::File::open(&ready_path)
                    .ok()?
                    .take(4097)
                    .read_to_end(&mut bytes)
                    .ok()?;
                if bytes.len() > 4096 {
                    return None;
                }
                let ready: Ready = serde_json::from_slice(&bytes).ok()?;
                return (ready.retained_original_handle
                    && ready.identity == identity
                    && child.try_wait().ok()?.is_none())
                .then_some(());
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
}

impl UiSpawner for PrivateUiSpawner {
    fn spawn(&self, program: &Path) -> Option<UiProcess> {
        if self.spawned.swap(true, Ordering::AcqRel)
            || std::env::current_exe().ok()?.with_file_name("okur-ui.exe") != program
            || !ordinary(program, false)
        {
            return None;
        }
        let mut child = Command::new(program)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .ok()?;
        if self.acknowledge(&mut child).is_none() {
            // No UI command has been released. Retire only this original
            // child handle; a forced exit remains a failed qualification.
            let _ = child.kill();
            let deadline = Instant::now() + Duration::from_secs(2);
            while child.try_wait().ok().flatten().is_none() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(10));
            }
            return None;
        }
        let input = child.stdin.take()?;
        let output = child.stdout.take()?;
        let error = child.stderr.take()?;
        Some(UiProcess {
            child: Box::new(child),
            input: Box::new(input),
            output: Box::new(output),
            error: Box::new(error),
        })
    }
}
