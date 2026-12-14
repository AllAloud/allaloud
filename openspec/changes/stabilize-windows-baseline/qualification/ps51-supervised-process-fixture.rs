// Benign native process for testing the sealed supervisor, never the reader.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Read;
    // The only descendant used by the crash-containment control.
    if std::env::args().skip(1).eq(["--benign-owned-sleeper"]) {
        std::thread::sleep(std::time::Duration::from_secs(30));
        return Ok(());
    }
    if std::env::args().skip(1).eq(["--benign-portable-sleeper"]) {
        std::thread::sleep(std::time::Duration::from_secs(120));
        return Ok(());
    }
    if std::env::args().skip(1).eq(["--benign-portable-unrelated"]) {
        std::thread::sleep(std::time::Duration::from_secs(600));
        return Ok(());
    }
    if std::env::args().skip(1).eq(["--benign-portable-quick"]) {
        return Ok(());
    }
    let mode = std::env::var("ALLALOUD_PS51_FIXTURE_MODE")?;
    if mode.starts_with("portable-") {
        return portable_fixture(&mode);
    }
    let mut expected = vec!["qualify-native-reading", "--render-endpoint", "--edge", "--await-supervisor"];
    if matches!(mode.as_str(), "selected" | "preview" | "selected-custom" | "preview-restart") {
        expected.extend(["--selected-profile", "--profile-voice", r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Speech\Voices\TokenEnums\NaturalVoiceEnumerator\MicrosoftWindows.Voice.en-US.Aria.2"]);
    }
    if matches!(mode.as_str(), "selected-custom" | "preview-restart") {
        expected.extend(["--profile-rate", "-2", "--profile-volume", "73"]);
    }
    if mode == "interruption" {
        expected.push("--interrupt-after-start");
    }
    let mut expected: Vec<String> = expected.into_iter().map(str::to_owned).collect();
    if matches!(mode.as_str(), "preview" | "preview-restart") {
        expected.push("--private-preview-settings".into());
        expected.push(std::env::current_dir()?.join("preview-settings").to_string_lossy().into_owned());
    }
    if matches!(mode.as_str(), "settings-only" | "settings-only-restart" | "settings-no-marker" | "settings-pre-modal-deadline" | "settings-modal-deadline") {
        let (rate, volume) = if mode == "settings-only-restart" { ("-2", "73") } else { ("0", "100") };
        expected = vec!["qualify-native-settings".into(), "--render-endpoint".into(),
            "--await-supervisor".into(), "--private-settings".into(),
            std::env::current_dir()?.join("preview-settings").to_string_lossy().into_owned(),
            "--profile-voice".into(), r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Speech\Voices\TokenEnums\NaturalVoiceEnumerator\MicrosoftWindows.Voice.en-US.Aria.2".into(),
            "--profile-rate".into(), rate.into(), "--profile-volume".into(), volume.into()];
    }
    if !std::env::args().skip(1).eq(expected) {
        return Err("unexpected benign child arguments".into());
    }
    if std::env::temp_dir() != std::env::current_dir()?.join("fixture-temp") {
        return Err("unexpected private child TEMP".into());
    }
    const READY: &[u8] = b"AllAloud-native-reading-supervised-v1\n";
    let mut received = Vec::new();
    std::io::stdin()
        .lock()
        .take((READY.len() + 4) as u64)
        .read_to_end(&mut received)?;
    let marker = received.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&received);
    if marker != READY {
        return Err(format!("benign gate refused exact bounded bytes: {received:02x?}").into());
    }
    println!("benign supervisor released original child");
    eprintln!("benign process fixture stderr");
    match mode.as_str() {
        "completion" | "interruption" | "selected" | "selected-custom" => {}
        "preview" | "preview-restart" => benign_preview_helper("")?,
        "settings-only" | "settings-only-restart" | "settings-no-marker" | "settings-pre-modal-deadline" | "settings-modal-deadline" => benign_preview_helper(&mode)?,
        "failure" => std::process::exit(23),
        "crash-residual" => {
            let child = std::process::Command::new(std::env::current_exe()?)
                .arg("--benign-owned-sleeper")
                .spawn()?;
            std::fs::write("owned-descendant-pid.txt", child.id().to_string())?;
            // Intentionally leave the synthetic child alive, with inherited
            // output streams, as an abrupt original reader failure would.
            std::process::exit(23);
        },
        "residual" => std::fs::write(std::env::temp_dir().join("owned-marker"), b"fixture")?,
        "sqlite-scratch" | "invalid-sqlite-scratch" => {
            // Shape-only control, not a real database or native provider.
            let root = std::env::temp_dir();
            let name = "1234567890abcdef1234567890abcdef.db";
            let mut db = vec![0u8; 4096];
            db[..16].copy_from_slice(b"SQLite format 3\0");
            if mode == "invalid-sqlite-scratch" {
                db[0] = 0;
            }
            std::fs::write(root.join(name), db)?;
            std::fs::write(root.join(format!("{name}-shm")), vec![0u8; 32768])?;
            let mut wal = vec![0u8; 32];
            wal[..4].copy_from_slice(&[0x37, 0x7f, 0x06, 0x82]);
            std::fs::write(root.join(format!("{name}-wal")), wal)?;
            std::fs::write(root.join(format!("{name}.ses")), b"synthetic")?;
        },
        "deadline" => std::thread::sleep(std::time::Duration::from_secs(120)),
        _ => std::process::exit(24),
    }
    Ok(())
}

// Standalone rustc fixture (no crate dependencies). The actual UI helper
// receives only EOF after the observer independently retains its handle.
#[cfg(windows)]
fn benign_preview_helper(mode: &str) -> Result<(), Box<dyn std::error::Error>> {
    use std::{fs, os::windows::io::AsRawHandle, process::{Command, Stdio}, thread, time::{Duration, Instant}};
    #[repr(C)]
    #[derive(Default)]
    struct FileTime { low: u32, high: u32 }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetProcessTimes(process: *mut std::ffi::c_void, creation: *mut FileTime, exit: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
    }
    let dir = std::env::current_dir()?;
    let exe = std::env::current_exe()?.with_file_name("okur-ui.exe");
    let mut helper = Command::new(exe).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        let (mut c, mut e, mut k, mut u) = (FileTime::default(), FileTime::default(), FileTime::default(), FileTime::default());
        // SAFETY: original owned child handle and four initialized outputs.
        if unsafe { GetProcessTimes(helper.as_raw_handle(), &mut c, &mut e, &mut k, &mut u) } == 0 {
            return Err("benign UI original creation unavailable".into());
        }
        let creation = (u64::from(c.high) << 32) | u64::from(c.low);
        let receipt = format!(r#"{{"pid":{},"reader_pid":{},"creation_filetime":"{}"}}"#, helper.id(), std::process::id(), creation);
        fs::write(dir.join("ui-launch.json.partial"), &receipt)?;
        fs::rename(dir.join("ui-launch.json.partial"), dir.join("ui-launch.json"))?;
        let ready = format!(r#"{{"pid":{},"reader_pid":{},"creation_filetime":"{}","retained_original_handle":true}}"#, helper.id(), std::process::id(), creation);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if helper.try_wait()?.is_some() || Instant::now() >= deadline {
                return Err("benign UI readiness unavailable".into());
            }
            if dir.join("ui-ready.json").is_file() {
                if fs::read_to_string(dir.join("ui-ready.json"))? != ready {
                    return Err("benign UI receipt mismatch".into());
                }
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        if mode == "settings-pre-modal-deadline" {
            thread::sleep(Duration::from_secs(120));
        } else if matches!(mode, "settings-only" | "settings-only-restart" | "settings-modal-deadline") {
            // Synthetic marker: test only the observer's slot contract.
            eprintln!("private settings-only actual Settings Center DialogShown");
            let deadline = Instant::now() + Duration::from_secs(10);
            while !dir.join("settings-modal-ready.json").is_file() {
                if helper.try_wait()?.is_some() || Instant::now() >= deadline {
                    return Err("benign settings modal receipt unavailable".into());
                }
                thread::sleep(Duration::from_millis(20));
            }
            if mode == "settings-only" {
                // Prove the old 90s total does not kill a verified modal.
                thread::sleep(Duration::from_secs(92));
            } else if mode == "settings-modal-deadline" {
                // Neither observer nor supervisor may extend the original
                // five-minute allowance, even with an idle live helper.
                thread::sleep(Duration::from_secs(310));
            }
        }
        drop(helper.stdin.take());
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(status) = helper.try_wait()? {
                if !status.success() { return Err("benign native UI failed".into()); }
                println!("benign original UI helper observed and cleanly exited");
                return Ok(());
            }
            if Instant::now() >= deadline { return Err("benign UI EOF deadline".into()); }
            thread::sleep(Duration::from_millis(20));
        }
    })();
    if result.is_err() && helper.try_wait()?.is_none() {
        let _ = helper.kill();
        let deadline = Instant::now() + Duration::from_secs(2);
        while helper.try_wait()?.is_none() && Instant::now() < deadline { thread::sleep(Duration::from_millis(10)); }
    }
    result
}
#[cfg(not(windows))]
fn benign_preview_helper(_mode: &str) -> Result<(), Box<dyn std::error::Error>> {
    Err("native Windows UI required".into())
}

// Ordinary-lane orchestration stand-in. It never uses audio, global input,
// Windows accessibility settings or application data.
fn portable_fixture(mode: &str) -> Result<(), Box<dyn std::error::Error>> {
    use std::{io::Read, process::Command, thread, time::Duration};
    let dir = std::env::current_dir()?;
    let settings = dir.join("portable-settings");
    let expected = ["beta-start".to_owned(), "--supervised-test".to_owned(),
        "--settings".to_owned(), settings.to_string_lossy().into_owned()];
    if !std::env::args().skip(1).eq(expected)
        || std::env::temp_dir() != dir.join("fixture-temp")
        || std::fs::read(settings.join("settings.toml"))? != include_bytes!("../../../../crates/okur/src/supervised-portable-profile.toml")
    {
        return Err("unexpected isolated portable fixture arguments/profile".into());
    }
    std::fs::write(dir.join("owned-original-pid.txt"), std::process::id().to_string())?;
    if mode == "portable-early-failure" {
        std::process::exit(23);
    }
    const READY: &[u8] = b"AllAloud-portable-supervised-v1\n";
    let mut received = Vec::new();
    std::io::stdin().lock().take((READY.len() + 4) as u64).read_to_end(&mut received)?;
    if received.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&received) != READY {
        return Err("benign portable gate refused".into());
    }
    println!("benign portable gate released");
    match mode {
        "portable-completion" => {
            let mut child = Command::new(std::env::current_exe()?).arg("--benign-portable-quick").spawn()?;
            if !child.wait()?.success() { return Err("benign child failed".into()); }
        }
        "portable-crash-residual" | "portable-deadline" | "portable-supervisor-loss" => {
            let child = Command::new(std::env::current_exe()?).arg("--benign-portable-sleeper").spawn()?;
            std::fs::write(dir.join("owned-descendant-pid.txt"), child.id().to_string())?;
            if mode == "portable-crash-residual" { std::process::exit(23); }
            thread::sleep(Duration::from_secs(120));
        }
        _ => return Err("unknown benign portable fixture mode".into()),
    }
    Ok(())
}
