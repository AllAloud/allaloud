//! Opt-in native subscription qualification. Never attaches to a user-selected or
//! foreground application: the test owns a fresh, synthetic process and its data.

use std::error::Error;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::{Duration, Instant};
use xa11y::{App, EventKind, Platform, RecvStatus, SubscribeOptions, Support};

struct Fixture {
    child: Child,
    directory: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

const FIXTURE: &str = r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
[Windows.Forms.Application]::EnableVisualStyles()
$form = [Windows.Forms.Form]::new()
$form.Text = 'AllAloud Synthetic Subscription Host'
$timer = [Windows.Forms.Timer]::new()
$timer.Interval = 100
$script:opened = $false
$timer.Add_Tick({
    if (!$script:opened -and (Test-Path -LiteralPath (Join-Path $env:ALLALOUD_FIXTURE_DIR 'go'))) {
        $script:opened = $true
        $dialog = [Windows.Forms.Form]::new()
        $dialog.Text = 'AllAloud Synthetic Subscription Child'
        $dialog.Show($form)
        $script:dialog = $dialog
    }
})
$form.Add_Shown({
    [IO.File]::WriteAllText((Join-Path $env:ALLALOUD_FIXTURE_DIR 'ready'), 'ready')
    $timer.Start()
})
[void]$form.ShowDialog()
"#;

impl Fixture {
    fn start() -> Result<Self, Box<dyn Error>> {
        let directory = std::env::temp_dir().join(format!(
            "allaloud-subscription-fixture-{}",
            std::process::id()
        ));
        // Never reuse a directory or attach to a process we did not spawn.
        std::fs::create_dir(&directory)?;
        let child = match Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Sta", "-Command", FIXTURE])
            .env("ALLALOUD_FIXTURE_DIR", &directory)
            .stderr(std::process::Stdio::piped())
            .spawn()
        {
            Ok(child) => child,
            Err(error) => {
                let _ = std::fs::remove_dir(&directory);
                return Err(error.into());
            }
        };
        let mut fixture = Self { child, directory };
        // Hosted Windows CI runners can take >15s on cold PowerShell + WinForms assembly load.
        let deadline = Instant::now() + Duration::from_secs(30);
        while !fixture.directory.join("ready").is_file() {
            if let Some(status) = fixture.child.try_wait()? {
                let mut err = String::new();
                if let Some(mut stderr) = fixture.child.stderr.take() {
                    let _ = std::io::Read::read_to_string(&mut stderr, &mut err);
                }
                return Err(format!(
                    "synthetic fixture exited early ({status}) before ready: {}",
                    err.trim()
                )
                .into());
            }
            if Instant::now() >= deadline {
                return Err("synthetic fixture did not become ready within 30s".into());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(fixture)
    }
}

#[test]
fn ia2_event_capability_is_explicit() -> Result<(), Box<dyn Error>> {
    let caps = xa11y::capabilities_for_backend(Some(Platform::Windows), None, Some("ia2"))?;
    for kind in [
        "focus_changed",
        "value_changed",
        "name_changed",
        "structure_changed",
        "window_opened",
        "window_closed",
        "window_activated",
        "window_deactivated",
        "selection_changed",
        "menu_opened",
        "menu_closed",
        "text_changed",
        "text_selection_changed",
        "announcement",
    ] {
        assert_ne!(
            caps.support(&format!("event:{kind}"))?,
            Support::Unsupported
        );
    }
    assert_eq!(caps.support("event:state_changed")?, Support::Unsupported);
    Ok(())
}

#[test]
#[ignore = "explicit isolated synthetic native desktop qualification only"]
fn public_uia_subscription_observes_owned_fixture() -> Result<(), Box<dyn Error>> {
    let mut fixture = Fixture::start()?;
    let pid = fixture.child.id();
    let provider = xa11y::provider_for_backend("uia")?;
    let app = App::by_pid_with(provider, pid, Duration::from_secs(5))?;
    let subscription =
        app.subscribe_with(&SubscribeOptions::new().kinds(["window_opened"]).buffer(32))?;
    std::fs::write(fixture.directory.join("go"), b"go")?;
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut observed = false;
    let mut next_sequence = 0;
    while Instant::now() < deadline {
        match subscription.recv_status(Duration::from_millis(200)) {
            RecvStatus::Event(event) => {
                // Do not log or retain any payload or target snapshot. Only this child
                // process and a loss-free contiguous stream are admissible.
                if event.app_pid != pid
                    || subscription.dropped() != 0
                    || event.sequence != next_sequence
                {
                    return Err("fixture subscription identity or loss violation".into());
                }
                next_sequence += 1;
                if matches!(event.kind, EventKind::WindowOpened)
                    && event
                        .target
                        .as_ref()
                        .and_then(|target| target.name.as_deref())
                        == Some("AllAloud Synthetic Subscription Child")
                {
                    observed = true;
                    break;
                }
            }
            RecvStatus::Timeout => {}
            RecvStatus::Disconnected => return Err("fixture subscription disconnected".into()),
        }
    }
    // Retire the fixture before dropping the subscription, on the isolated
    // test process only. No reader or keyboard callback participates.
    fixture.child.kill()?;
    fixture.child.wait()?;
    drop(subscription);
    assert!(observed, "no synthetic window-open event was observed");
    Ok(())
}
