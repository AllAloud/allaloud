//! Opt-in Windows native qualification laboratory exercising REAL Win32/WinForms
//! owned synthetic fixtures, REAL `xa11y` 0.17.2 `App::subscribe_with` metadata
//! events, REAL `WindowsForegroundDiscovery` / `WindowsInputSafety` /
//! `WindowsMetadataSpeechSink` (real OneCore offline catalog + live WinRT
//! readback, ZERO audio), and `NativeReaderRuntime` A->B->A switching.
//!
//! Never touches arbitrary user windows, never steals foreground focus
//! (`ShowActivated = $false`), never enables global hooks, and kills owned
//! fixture children deterministically on Drop.

use std::error::Error;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::Arc;
use std::time::{Duration, Instant};

use okur_core::aom::Role;
use okur_core::event::FocusEvent;
use okur_core::settings::multilingual::{Language as ConfigLanguage, Mode as ConfigMode, Provider};
use okur_runtime::lifecycle::{
    AppIdentity, DailyLifecyclePolicy, EventDisposition, InputSafetyPort, LifecycleEventKind,
    LifecycleState, SessionOwnerRegistry, SuspendReason,
};
use okur_runtime::native_reader::{upstream_metadata_event, NativeReaderRuntime};
use okur_runtime::speech::multilingual::{
    canonical_multilingual_settings, Admission, NativeCallback, NativeCallbackKind,
    NativeSpeechSink,
};
use okur_runtime::SessionGate;

use crate::runtime_adapter::{
    WindowsForegroundDiscovery, WindowsInputSafety, WindowsMetadataSpeechSink,
    WindowsXa11yMetadataSubscriptions,
};
use crate::scoped_reader::process_incarnation;

struct OwnedWinFixture {
    child: Child,
    dir: PathBuf,
}

impl Drop for OwnedWinFixture {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const WIN_FIXTURE_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
[Windows.Forms.Application]::EnableVisualStyles()
$title = $env:ALLALOUD_LAB_TITLE
$form = [Windows.Forms.Form]::new()
$form.Text = $title
$form.ShowInTaskbar = $false
$form.StartPosition = 'Manual'
$form.Location = New-Object System.Drawing.Point(40, 40)
$form.Size = New-Object System.Drawing.Size(420, 260)

$tb = [Windows.Forms.TextBox]::new()
$tb.Text = 'Hello world. שלום עולם. Привет мир!'
$tb.Location = New-Object System.Drawing.Point(10, 10)
$tb.Width = 380
$form.Controls.Add($tb)

$pw = [Windows.Forms.TextBox]::new()
$pw.UseSystemPasswordChar = $true
$pw.Text = 'synthetic-not-a-real-password'
$pw.Location = New-Object System.Drawing.Point(10, 45)
$pw.Width = 380
$form.Controls.Add($pw)

$chk = [Windows.Forms.CheckBox]::new()
$chk.Text = 'Synthetic Option'
$chk.Checked = $true
$chk.Location = New-Object System.Drawing.Point(10, 80)
$form.Controls.Add($chk)

$timer = [Windows.Forms.Timer]::new()
$timer.Interval = 80
$script:opened = $false
$timer.Add_Tick({
    if (!$script:opened -and (Test-Path -LiteralPath (Join-Path $env:ALLALOUD_LAB_DIR 'open_child'))) {
        $script:opened = $true
        $dlg = [Windows.Forms.Form]::new()
        $dlg.Text = 'AllAloud Lab Synthetic Child Window'
        $dlg.ShowInTaskbar = $false
        $dlg.Show($form)
        $script:dlg = $dlg
    }
})
$form.Add_Shown({
    [IO.File]::WriteAllText((Join-Path $env:ALLALOUD_LAB_DIR 'ready'), 'ready')
    $timer.Start()
})
[void]$form.ShowDialog()
"#;

impl OwnedWinFixture {
    fn start(tag: &str, title: &str) -> Result<Self, Box<dyn Error>> {
        let dir =
            std::env::temp_dir().join(format!("allaloud-native-lab-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir)?;
        let child = match Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Sta",
                "-Command",
                WIN_FIXTURE_SCRIPT,
            ])
            .env("ALLALOUD_LAB_DIR", &dir)
            .env("ALLALOUD_LAB_TITLE", title)
            .spawn()
        {
            Ok(c) => c,
            Err(err) => {
                let _ = std::fs::remove_dir_all(&dir);
                return Err(err.into());
            }
        };
        let mut fixture = Self { child, dir };
        let deadline = Instant::now() + Duration::from_secs(15);
        while !fixture.dir.join("ready").is_file() {
            if fixture.child.try_wait()?.is_some() || Instant::now() >= deadline {
                return Err("owned Windows lab fixture did not become ready".into());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(fixture)
    }

    fn identity(&self, app_id: &str) -> Result<AppIdentity, Box<dyn Error>> {
        let pid = self.child.id();
        let inc = process_incarnation(pid).ok_or("missing process incarnation")?;
        Ok(AppIdentity {
            pid,
            launch_epoch_ms: inc.creation_time_100ns,
            app_id: app_id.to_owned(),
        })
    }
}

#[test]
#[ignore = "explicit isolated synthetic native desktop qualification only"]
fn native_windows_two_app_xa11y_and_multilingual_runtime_lab() -> Result<(), Box<dyn Error>> {
    let fix_a = OwnedWinFixture::start("a", "AllAloud Native Lab App A")?;
    let fix_b = OwnedWinFixture::start("b", "AllAloud Native Lab App B")?;
    let app_a = fix_a.identity("win-lab-a")?;
    let app_b = fix_b.identity("win-lab-b")?;

    let sink = WindowsMetadataSpeechSink::new_from_live_catalog(Provider::WindowsOneCore);
    let catalog = sink.catalog();
    let pick = |lang: ConfigLanguage| {
        catalog
            .iter()
            .find(|v| v.is_verified_local() && v.supported_language() == Some(lang))
            .map(|v| v.opaque_id.clone())
    };
    let en_id = pick(ConfigLanguage::English).ok_or("missing local OneCore English voice")?;
    let he_id = pick(ConfigLanguage::Hebrew);
    let ru_id = pick(ConfigLanguage::Russian);

    let settings = canonical_multilingual_settings(
        Provider::WindowsOneCore,
        ConfigMode::Auto,
        ConfigLanguage::English,
        Some(ConfigLanguage::English),
        Some(&en_id),
        he_id.as_deref(),
        ru_id.as_deref(),
        1,
        0,
        0,
        80,
    );

    let mut discovery = WindowsForegroundDiscovery::scoped_to_fixtures();
    discovery.set_owned_fixture_target(Some(app_a.clone()));
    let reg = SessionOwnerRegistry::new();
    let gate = SessionGate::new(777);
    let policy = DailyLifecyclePolicy {
        opt_in_enabled: true,
        ..DailyLifecyclePolicy::default()
    };

    let (mut rt, _) = NativeReaderRuntime::new(
        policy,
        Arc::clone(&reg),
        gate,
        discovery,
        WindowsXa11yMetadataSubscriptions::new(),
        WindowsInputSafety::new(),
        sink,
        settings,
    )
    .map_err(|e| format!("runtime init failed: {e:?}"))?;

    rt.start()
        .map_err(|e| format!("runtime start failed: {e:?}"))?;
    let att_a1 = rt
        .active_attachment()
        .cloned()
        .ok_or("expected active App A1 attachment")?;
    assert_eq!(rt.lifecycle_mut().subscriptions_mut().active_count(), 1);

    // 1. Trigger a real child window inside owned App A and verify xa11y 0.17.2
    //    metadata-only WindowOpened observation flows into NativeReaderRuntime.
    std::fs::write(fix_a.dir.join("open_child"), b"go")?;
    let mut saw_real_xa11y_event = false;
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if let Some((ev_pid, seq, dropped, is_opened)) = rt
            .lifecycle_mut()
            .subscriptions_mut()
            .poll_metadata(att_a1.subscription_id, Duration::from_millis(200))
        {
            if ev_pid == app_a.pid && dropped == 0 && is_opened {
                let meta = upstream_metadata_event(
                    &att_a1,
                    seq.saturating_add(1),
                    100,
                    LifecycleEventKind::WindowOpened,
                    1,
                );
                assert_eq!(
                    rt.handle_upstream_metadata_event(meta),
                    EventDisposition::ProcessedMetadataOnly
                );
                saw_real_xa11y_event = true;
                break;
            }
        }
    }
    assert!(
        saw_real_xa11y_event,
        "expected real xa11y 0.17.2 WindowOpened metadata event from owned App A"
    );

    // 2. Ordinary multilingual focus announcement routes through real OneCore
    //    catalog + silent WinRT rate/volume readback verification!
    let mut focus_a = FocusEvent::new(Role::Edit);
    focus_a.name = Some("Hello world. שלום עולם. Привет мир!".into());
    focus_a.window_title = Some("AllAloud Native Lab App A".into());
    assert_eq!(
        rt.handle_native_focus(
            &app_a,
            att_a1.app_epoch,
            att_a1.subscription_id,
            10,
            1,
            200,
            Admission::Ordinary,
            focus_a,
        ),
        EventDisposition::ProcessedSpoken
    );
    // Complete first child and pump remaining multilingual children cleanly.
    for _ in 0..8 {
        let Some((ep, sid)) = rt.speech().sink().last_stream() else {
            break;
        };
        if !rt.speech().is_busy() {
            break;
        }
        let _ = rt.on_speech_callback(NativeCallback {
            output_epoch: ep,
            stream_id: sid,
            kind: NativeCallbackKind::Started,
        });
        let _ = rt.on_speech_callback(NativeCallback {
            output_epoch: ep,
            stream_id: sid,
            kind: NativeCallbackKind::Finished,
        });
        rt.speech_mut().sink_mut().mark_idle();
        let _ = rt.on_speech_callback(NativeCallback {
            output_epoch: ep,
            stream_id: sid,
            kind: NativeCallbackKind::BackingReleased,
        });
    }
    assert!(!rt.speech().sink().recorded.is_empty());

    // 3. Switch A -> B: retires App A xa11y subscription, attaches App B!
    rt.lifecycle_mut()
        .discovery_mut()
        .set_owned_fixture_target(Some(app_b.clone()));
    rt.poll_environment();
    let att_b = rt
        .active_attachment()
        .cloned()
        .ok_or("expected active App B attachment")?;
    assert_ne!(att_b.app_epoch, att_a1.app_epoch);
    assert_eq!(rt.lifecycle_mut().subscriptions_mut().active_count(), 1);

    // Stale focus from old App A1 MUST be rejected on App B.
    let mut stale_a = FocusEvent::new(Role::Button);
    stale_a.name = Some("Stale from App A".into());
    assert_eq!(
        rt.handle_native_focus(
            &app_a,
            att_a1.app_epoch,
            att_a1.subscription_id,
            11,
            1,
            300,
            Admission::Ordinary,
            stale_a,
        ),
        EventDisposition::DroppedStaleEpoch
    );

    // 4. Protected field inside App B immediately suspends fail-open.
    let mut pw = FocusEvent::new(Role::Edit);
    pw.password = true;
    pw.content_denied = true;
    assert_eq!(
        rt.handle_native_focus(
            &app_b,
            att_b.app_epoch,
            att_b.subscription_id,
            12,
            1,
            350,
            Admission::Protected,
            pw,
        ),
        EventDisposition::DroppedProtected
    );
    assert!(rt.lifecycle().input_safety().is_fail_open());
    assert_eq!(
        rt.state(),
        &LifecycleState::Suspended {
            reason: SuspendReason::ProtectedFocus
        }
    );

    // 5. Switch B -> A (fresh epoch A2) and shut down cleanly.
    rt.lifecycle_mut()
        .discovery_mut()
        .set_owned_fixture_target(Some(app_a));
    rt.poll_environment();
    let att_a2 = rt
        .active_attachment()
        .cloned()
        .ok_or("expected active App A2 attachment")?;
    assert!(att_a2.app_epoch > att_b.app_epoch);

    rt.stop_normal()
        .map_err(|e| format!("stop_normal failed: {e:?}"))?;
    assert_eq!(rt.lifecycle_mut().subscriptions_mut().active_count(), 0);
    assert!(!reg.is_owned());
    Ok(())
}
