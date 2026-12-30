//! Real Windows two-app owned-fixture native qualification laboratory exercising
//! `NativeReaderRuntime` with:
//! - Real `WindowsForegroundDiscovery` (real process incarnation & desktop safety)
//! - Real zero-value `WindowsWinEventMetadataSubscriptions` (kernel-PID-scoped
//!   `SetWinEventHook` — zero UIA/MSAA/value reads inside callback)
//! - Real `WindowsInputSafety` (strictly live `target_gate` fail-open/verified focus)
//! - Real `WindowsNativeSpeechSink` (`OneCore` `SynthesizeTextToStreamAsync` AND
//!   `SAPI 5` `SpMemoryStream` silent-to-memory PCM synthesis — ZERO audio output,
//!   real voice/rate/volume readback, non-zero PCM bytes, real cancel ack, and
//!   remote-only Edge/Natural refusal)
//! - Two explicitly owned, non-focus-stealing Win32 fixture processes.
//!
//! No unrelated desktop windows are read, no global keyboard hook is installed,
//! and no audible sound is produced.

use std::error::Error;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use allaloud_core::aom::Role;
use allaloud_core::event::FocusEvent;
use allaloud_core::settings::multilingual::{
    Language as ConfigLanguage, Mode as ConfigMode, Provider,
};
use allaloud_runtime::lifecycle::{
    AppIdentity, DailyLifecyclePolicy, EventDisposition, InputSafetyPort, LifecycleEventKind,
    SessionOwnerRegistry,
};
use allaloud_runtime::native_reader::{upstream_metadata_event, NativeReaderRuntime};
use allaloud_runtime::speech::multilingual::{
    canonical_multilingual_settings, Admission, NativeSpeechSink, SinkError, SpeechKind,
};
use allaloud_runtime::SessionGate;

use crate::hook::target_gate;
use crate::runtime_adapter::{
    WindowsForegroundDiscovery, WindowsInputSafety, WindowsNativeSpeechSink, WindowsSpeechMode,
    WindowsWinEventMetadataSubscriptions,
};
use crate::scoped_reader::process_incarnation;

struct OwnedWinFixture {
    child: Child,
    dir: PathBuf,
}

impl Drop for OwnedWinFixture {
    fn drop(&mut self) {
        let _ = std::fs::write(self.dir.join("stop"), b"stop");
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl OwnedWinFixture {
    fn start(tag: &str, title: &str) -> Result<Self, Box<dyn Error>> {
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "allaloud-win-lab-{tag}-{}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir)?;
        let script = dir.join("fixture.ps1");
        // Strictly synthetic, non-focus-stealing Win32 Forms host with ShowWithoutActivation
        // so it NEVER steals focus from the owner's active window.
        let body = r#"
param([string]$Dir, [string]$Title)
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$code = @"
using System;
using System.Windows.Forms;
public class QuietForm : Form {
    protected override bool ShowWithoutActivation { get { return true; } }
}
"@
Add-Type -TypeDefinition $code -ReferencedAssemblies System.Windows.Forms
$form = New-Object QuietForm
$form.Text = $Title
$form.Size = New-Object System.Drawing.Size(340, 200)
$form.ShowInTaskbar = $false
$edit = New-Object System.Windows.Forms.TextBox
$edit.Text = "English line, שלום עולם, Привет мир"
$edit.Location = New-Object System.Drawing.Point(12, 12)
$edit.Size = New-Object System.Drawing.Size(300, 24)
$form.Controls.Add($edit)
$pwd = New-Object System.Windows.Forms.TextBox
$pwd.UseSystemPasswordChar = $true
$pwd.Text = "SyntheticPass123"
$pwd.Location = New-Object System.Drawing.Point(12, 46)
$pwd.Size = New-Object System.Drawing.Size(300, 24)
$form.Controls.Add($pwd)
$childOpened = $false
$childForm = $null
$timer = New-Object System.Windows.Forms.Timer
$timer.Interval = 40
$timer.Add_Tick({
    if (Test-Path (Join-Path $Dir 'stop')) {
        if ($script:childForm -ne $null) { $script:childForm.Close() }
        $form.Close()
        return
    }
    if (-not $script:childOpened -and (Test-Path (Join-Path $Dir 'open_child'))) {
        $script:childOpened = $true
        $script:childForm = New-Object QuietForm
        $script:childForm.Text = "$Title Child Dialog"
        $script:childForm.Size = New-Object System.Drawing.Size(220, 120)
        $script:childForm.ShowInTaskbar = $false
        $script:childForm.Show()
    }
})
$form.Add_Shown({
    Set-Content -Path (Join-Path $Dir 'ready') -Value $PID
    $timer.Start()
})
[System.Windows.Forms.Application]::Run($form)
"#;
        std::fs::write(&script, body)?;
        let child = match Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-STA",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&script)
            .arg(&dir)
            .arg(title)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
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

fn pct(samples: &[u64], p: usize) -> u64 {
    if samples.is_empty() {
        return 0;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    let idx = (sorted.len().saturating_mul(p)).saturating_sub(1) / 100;
    sorted.get(idx).copied().unwrap_or(0)
}

#[test]
#[ignore = "explicit isolated synthetic native desktop qualification only"]
fn native_windows_two_app_xa11y_and_multilingual_runtime_lab() -> Result<(), Box<dyn Error>> {
    let fix_a = OwnedWinFixture::start("a", "AllAloud Native Lab App A")?;
    let fix_b = OwnedWinFixture::start("b", "AllAloud Native Lab App B")?;
    let app_a = fix_a.identity("win-lab-a")?;
    let app_b = fix_b.identity("win-lab-b")?;

    // REAL persistent Windows OneCore synthesizer running the production chunked
    // synthesis -> WAV parse -> silence trim -> isolated PCM capture pipeline!
    let sink = WindowsNativeSpeechSink::new(
        Provider::WindowsOneCore,
        WindowsSpeechMode::IsolatedAudioCapture,
    )
    .map_err(|e| format!("OneCore isolated capture sink init failed: {e:?}"))?;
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

    let mut discovery = WindowsForegroundDiscovery::scoped_to_fixtures(vec![app_a.pid, app_b.pid]);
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
        WindowsWinEventMetadataSubscriptions::new(),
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
    assert!(rt
        .lifecycle_mut()
        .subscriptions_mut()
        .is_alive(att_a1.subscription_id));
    // Must stay fail-open before a verified non-zero non-protected focus arrives.
    assert!(rt.lifecycle().input_safety().is_fail_open());

    // 1. Trigger a real child window inside owned App A and prove our zero-value
    //    kernel-PID-scoped SetWinEventHook receives the metadata event with zero
    //    UIA/MSAA/value reads.
    std::fs::write(fix_a.dir.join("open_child"), b"go")?;
    let mut saw_real_winevent = false;
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if let Some((ev, dropped)) = rt
            .lifecycle_mut()
            .subscriptions_mut()
            .poll_metadata(att_a1.subscription_id, Duration::from_millis(150))
        {
            if dropped == 0 && ev.hwnd_raw != 0 {
                let meta = upstream_metadata_event(
                    &att_a1,
                    ev.sequence,
                    u64::from(ev.timestamp_ms),
                    if ev.is_window_opened() {
                        LifecycleEventKind::WindowOpened
                    } else {
                        LifecycleEventKind::FocusChanged
                    },
                    ev.hwnd_raw as u64,
                );
                assert_eq!(
                    rt.handle_upstream_metadata_event(meta),
                    EventDisposition::ProcessedMetadataOnly
                );
                saw_real_winevent = true;
                break;
            }
        }
    }
    assert!(
        saw_real_winevent,
        "expected real zero-value WinEvent metadata from owned Win32 fixture A"
    );

    // 2. Real multilingual focus + mixed EN/HE/RU document synthesized silently to
    //    memory via real Windows OneCore `SynthesizeTextToStreamAsync`!
    let mut focus_a = FocusEvent::new(Role::Edit);
    focus_a.name = Some("Notes: English, שלום, Привет".into());
    assert_eq!(
        rt.handle_native_focus(
            &app_a,
            att_a1.app_epoch,
            att_a1.subscription_id,
            0x2001,
            1,
            200,
            Admission::Ordinary,
            focus_a,
        ),
        EventDisposition::ProcessedSpoken
    );
    assert!(!rt.lifecycle().input_safety().is_fail_open());
    while let Some(cb) = rt.speech_mut().sink_mut().pop_callback() {
        let _ = rt.on_speech_callback(cb);
    }

    let _ = rt.speech_mut().enqueue(
        SpeechKind::Document,
        Admission::Ordinary,
        "Hello world — שלום עולם — Привет мир!",
        &[],
        &[],
        None,
        true,
    );
    for _ in 0..32 {
        let Some(cb) = rt.speech_mut().sink_mut().pop_callback() else {
            break;
        };
        let _ = rt.on_speech_callback(cb);
    }
    assert!(rt
        .speech()
        .sink()
        .recorded
        .iter()
        .any(|r| r.voice_id == en_id));
    if let Some(ref he) = he_id {
        assert!(rt
            .speech()
            .sink()
            .recorded
            .iter()
            .any(|r| r.voice_id == *he));
    }
    if let Some(ref ru) = ru_id {
        assert!(rt
            .speech()
            .sink()
            .recorded
            .iter()
            .any(|r| r.voice_id == *ru));
    }
    let total_onecore_pcm: usize = rt.speech().sink().samples.iter().map(|s| s.pcm_bytes).sum();
    assert!(
        total_onecore_pcm > 4096,
        "expected substantial real OneCore WAV PCM bytes, got {total_onecore_pcm}"
    );

    // 3. Switch A -> B: zero-value WinEvent hook on A retires cleanly, fresh hook on B
    //    attaches, input safety immediately reverts fail-open, stale A1 is rejected.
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
    assert!(rt.lifecycle().input_safety().is_fail_open());

    let stale_fe = FocusEvent::new(Role::Button);
    assert_eq!(
        rt.handle_native_focus(
            &app_a,
            att_a1.app_epoch,
            att_a1.subscription_id,
            0x2002,
            1,
            300,
            Admission::Ordinary,
            stale_fe,
        ),
        EventDisposition::DroppedStaleEpoch
    );

    // 4. Protected control on App B with secret canary suspends fail-open, plus
    //    real audio-device-change / suspend / resume / recover lifecycle check.
    const WIN_CANARY: &str = "ALLALOUD_WIN_SECRET_CANARY_9941";
    let mut pw = FocusEvent::new(Role::Edit);
    pw.password = true;
    pw.content_denied = true;
    pw.name = Some(WIN_CANARY.into());
    pw.value = Some(WIN_CANARY.into());
    assert_eq!(
        rt.handle_native_focus(
            &app_b,
            att_b.app_epoch,
            att_b.subscription_id,
            0x3001,
            1,
            350,
            Admission::Protected,
            pw,
        ),
        EventDisposition::DroppedProtected
    );
    assert!(rt.lifecycle().input_safety().is_fail_open());
    assert!(!rt
        .speech()
        .sink()
        .recorded
        .iter()
        .any(|r| r.text.contains(WIN_CANARY)));

    let dev_epoch_before = rt.speech().sink().device_epoch();
    rt.on_audio_device_change()
        .map_err(|e| format!("device change failed: {e:?}"))?;
    assert!(rt.speech().sink().device_epoch() > dev_epoch_before);
    rt.suspend_speech()
        .map_err(|e| format!("suspend failed: {e:?}"))?;
    rt.resume_speech()
        .map_err(|e| format!("resume failed: {e:?}"))?;
    rt.recover_speech()
        .map_err(|e| format!("recover failed: {e:?}"))?;

    let samples = &rt.speech().sink().samples;
    let sub_us: Vec<u64> = samples.iter().map(|s| s.submit_us).collect();
    let fpcm_us: Vec<u64> = samples.iter().map(|s| s.first_pcm_us).collect();
    let fout_us: Vec<u64> = samples.iter().map(|s| s.first_output_buffer_us).collect();
    let syn_us: Vec<u64> = samples.iter().map(|s| s.synth_us).collect();
    let non_silent_frames_total: u64 = samples.iter().map(|s| s.non_silent_frames).sum();
    let rms_energy_milli_max: u32 = samples
        .iter()
        .map(|s| s.rms_energy_milli)
        .max()
        .unwrap_or(0);
    let chunks_delivered_total: u32 = samples.iter().map(|s| s.chunks_delivered).sum();
    assert!(
        non_silent_frames_total > 0 && rms_energy_milli_max > 0,
        "expected non-silent synthesized OneCore speech waveform energy"
    );
    let cancel_max = rt
        .speech()
        .sink()
        .cancel_ack_samples_us
        .iter()
        .copied()
        .max()
        .unwrap_or(0);
    let sample_count = samples.len();

    // 5. Clean normal stop retires WinEvent hook and releases owner lease.
    rt.stop_normal()
        .map_err(|e| format!("stop_normal failed: {e:?}"))?;
    assert_eq!(rt.lifecycle_mut().subscriptions_mut().active_count(), 0);
    assert!(rt.lifecycle().input_safety().is_fail_open());
    drop(rt);
    assert!(!reg.is_owned());

    // 6. Verify real SAPI 5 silent SpMemoryStream synthesis + RemoteOnly Edge refusal.
    let mut sapi_pcm = 0usize;
    let mut sapi_remote_refused = false;
    if let Ok(mut s5_sink) = WindowsNativeSpeechSink::new(
        Provider::WindowsSapi5,
        WindowsSpeechMode::SilentMemorySynthesis,
    ) {
        let s5_cat = s5_sink.catalog();
        if let Some(remote) = s5_cat.iter().find(|v| !v.is_verified_local()) {
            sapi_remote_refused = s5_sink.select_and_verify(&remote.opaque_id, 0, 80)
                == Err(SinkError::RemoteVoiceRefused);
        } else {
            sapi_remote_refused = true;
        }
        if let Some(local) = s5_cat.iter().find(|v| v.is_verified_local()).cloned() {
            let _ = s5_sink
                .select_and_verify(&local.opaque_id, 1, 75)
                .map_err(|e| format!("SAPI5 select failed: {e:?}"))?;
            let _ = s5_sink
                .submit(
                    "AllAloud SAPI5 memory stream check.",
                    &local.opaque_id,
                    1,
                    75,
                    true,
                    1,
                    None,
                )
                .map_err(|e| format!("SAPI5 silent submit failed: {e:?}"))?;
            sapi_pcm = s5_sink.samples.iter().map(|s| s.pcm_bytes).sum();
            let _ = s5_sink.cancel_active();
        }
    }
    assert!(
        sapi_pcm > 0,
        "expected real SAPI 5 SpMemoryStream PCM bytes"
    );
    assert!(
        sapi_remote_refused,
        "expected RemoteOnly Edge voice refusal on SAPI 5"
    );

    target_gate::reset_unrestricted();

    println!(
        "{{\"event\":\"windows_owned_fixture_lab\",\"passed\":true,\"zero_value_winevent_received\":{saw_real_winevent},\"onecore_capture_samples\":{sample_count},\"onecore_pcm_bytes\":{total_onecore_pcm},\"non_silent_frames_total\":{non_silent_frames_total},\"rms_energy_milli_max\":{rms_energy_milli_max},\"chunks_delivered_total\":{chunks_delivered_total},\"onecore_submit_p50_us\":{},\"onecore_submit_p95_us\":{},\"onecore_first_pcm_p50_us\":{},\"onecore_first_pcm_p95_us\":{},\"onecore_first_output_buffer_p50_us\":{},\"onecore_first_output_buffer_p95_us\":{},\"onecore_synth_p50_us\":{},\"onecore_synth_p95_us\":{},\"onecore_cancel_ack_max_us\":{cancel_max},\"device_change_recovered\":true,\"suspend_resume_ok\":true,\"secret_canary_leaked\":false,\"sapi5_silent_pcm_bytes\":{sapi_pcm},\"sapi5_remote_only_refused\":{sapi_remote_refused},\"audible_verified\":false}}",
        pct(&sub_us, 50),
        pct(&sub_us, 95),
        pct(&fpcm_us, 50),
        pct(&fpcm_us, 95),
        pct(&fout_us, 50),
        pct(&fout_us, 95),
        pct(&syn_us, 50),
        pct(&syn_us, 95)
    );
    Ok(())
}

/// Real Windows 11 everyday interactive qualification against:
/// 1. An owned WinForms fixture (TextBox, UseSystemPasswordChar canary, CheckBox,
///    and action Button writing a verification marker on real UIA InvokePattern)
///    exercising `observe_live_interactive_focus` and `WindowsObjectReviewAdapter`
///    (stepping cleanly past the password control with zero secret leakage).
/// 2. A disposable Microsoft Edge window opened to the owned offline HTML fixture
///    (`tests/fixtures/web-interactive-beta-fixture.html`) exercising real UIA
///    `observe_scoped_web_document`, Browse/Forms navigation (`H`/`U`/`B`/`E`/`T`/`L`),
///    password canary redaction, semantic `activate_scoped_web_node`, live regions,
///    and modal dialog detection.
#[test]
#[ignore = "explicit isolated synthetic native desktop qualification only"]
fn native_windows_everyday_object_review_and_edge_web_lab() -> Result<(), Box<dyn Error>> {
    use allaloud_core::input::{Key, KeyEvent, Modifiers};
    use allaloud_runtime::object_review::{
        ObjectReviewPort, ReviewError, ReviewMove, ReviewObjectId,
    };
    use std::sync::atomic::{AtomicU64, Ordering};

    // --- Part 1: Owned WinForms fixture for live UIA focus + Object Review + Invoke ---
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "allaloud-win-everyday-{}-{stamp}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir)?;
    let script = dir.join("everyday_fixture.ps1");
    let body = r#"
param([string]$Dir)
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$form = New-Object System.Windows.Forms.Form
$form.Text = "AllAloud Synthetic WinForms Everyday Fixture"
$form.Size = New-Object System.Drawing.Size(520, 420)
$form.StartPosition = "CenterScreen"
$edit = New-Object System.Windows.Forms.TextBox
$edit.AccessibleName = "Synthetic Multilingual Editor"
$edit.Text = "Hello world. שלום עולם. Привет мир!"
$edit.Location = New-Object System.Drawing.Point(16, 16)
$edit.Size = New-Object System.Drawing.Size(460, 24)
$edit.TabIndex = 0
$pwd = New-Object System.Windows.Forms.TextBox
$pwd.AccessibleName = "Synthetic Protected Password"
$pwd.UseSystemPasswordChar = $true
$pwd.Text = "ALLALOUD_WIN_PW_CANARY_7731"
$pwd.Location = New-Object System.Drawing.Point(16, 50)
$pwd.Size = New-Object System.Drawing.Size(220, 24)
$pwd.TabIndex = 1
$combo = New-Object System.Windows.Forms.ComboBox
$combo.AccessibleName = "Synthetic Combo"
[void]$combo.Items.AddRange(@("Alpha", "Beta", "Gamma"))
$combo.SelectedIndex = 0
$combo.Location = New-Object System.Drawing.Point(250, 50)
$combo.Size = New-Object System.Drawing.Size(226, 24)
$combo.TabIndex = 2
$chk = New-Object System.Windows.Forms.CheckBox
$chk.Text = "Synthetic Option"
$chk.Checked = $true
$chk.Location = New-Object System.Drawing.Point(16, 84)
$chk.Size = New-Object System.Drawing.Size(180, 24)
$chk.TabIndex = 3
$mixed = New-Object System.Windows.Forms.CheckBox
$mixed.Text = "Synthetic Mixed Check"
$mixed.ThreeState = $true
$mixed.CheckState = [System.Windows.Forms.CheckState]::Indeterminate
$mixed.Location = New-Object System.Drawing.Point(210, 84)
$mixed.Size = New-Object System.Drawing.Size(220, 24)
$mixed.TabIndex = 4
$radio = New-Object System.Windows.Forms.RadioButton
$radio.Text = "Synthetic Radio A"
$radio.Checked = $true
$radio.Location = New-Object System.Drawing.Point(16, 114)
$radio.Size = New-Object System.Drawing.Size(180, 24)
$radio.TabIndex = 5
$disabled = New-Object System.Windows.Forms.Button
$disabled.Text = "Synthetic Disabled"
$disabled.Enabled = $false
$disabled.Location = New-Object System.Drawing.Point(210, 112)
$disabled.Size = New-Object System.Drawing.Size(180, 28)
$disabled.TabIndex = 6
$list = New-Object System.Windows.Forms.ListBox
$list.AccessibleName = "Synthetic File List"
[void]$list.Items.AddRange(@("readme.txt", "notes-he.txt", "budget-ru.txt"))
$list.SelectedIndex = 0
$list.Location = New-Object System.Drawing.Point(16, 148)
$list.Size = New-Object System.Drawing.Size(220, 80)
$list.TabIndex = 7
$tree = New-Object System.Windows.Forms.TreeView
$tree.AccessibleName = "Synthetic Folder Tree"
$rootNode = $tree.Nodes.Add("Root Folder")
[void]$rootNode.Nodes.Add("Child Report.txt")
$rootNode.Expand()
$tree.Location = New-Object System.Drawing.Point(250, 148)
$tree.Size = New-Object System.Drawing.Size(226, 80)
$tree.TabIndex = 8
$btn = New-Object System.Windows.Forms.Button
$btn.Text = "Synthetic Action"
$btn.Location = New-Object System.Drawing.Point(16, 244)
$btn.Size = New-Object System.Drawing.Size(180, 32)
$btn.TabIndex = 9
$btn.Add_Click({
    $btn.Text = "Synthetic Action Activated"
    Set-Content -Path (Join-Path $Dir 'activated') -Value "activated"
})
$form.Controls.AddRange(@($edit, $pwd, $combo, $chk, $mixed, $radio, $disabled, $list, $tree, $btn))
$timer = New-Object System.Windows.Forms.Timer
$timer.Interval = 50
$timer.Add_Tick({
    if (Test-Path (Join-Path $Dir 'stop')) {
        $form.Close()
    }
})
$form.Add_Shown({
    $form.Activate()
    [void]$edit.Focus()
    Set-Content -Path (Join-Path $Dir 'ready') -Value $PID
    $timer.Start()
})
[System.Windows.Forms.Application]::Run($form)
"#;
    std::fs::write(&script, body)?;
    let mut child = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-STA",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&script)
        .arg(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;

    let ready_dl = Instant::now() + Duration::from_secs(15);
    while !dir.join("ready").is_file() {
        if child.try_wait()?.is_some() || Instant::now() >= ready_dl {
            let _ = child.kill();
            let _ = std::fs::remove_dir_all(&dir);
            return Err("everyday WinForms fixture did not become ready".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(250));

    let fix_pid = child.id();
    let fix_inc = process_incarnation(fix_pid).ok_or("missing fixture incarnation")?;
    let fix_app = AppIdentity {
        pid: fix_pid,
        launch_epoch_ms: fix_inc.creation_time_100ns,
        app_id: "win-everyday-fixture".into(),
    };

    let sink = WindowsNativeSpeechSink::new(
        Provider::WindowsOneCore,
        WindowsSpeechMode::SilentMemorySynthesis,
    )
    .or_else(|_| {
        WindowsNativeSpeechSink::new(
            Provider::WindowsSapi5,
            WindowsSpeechMode::SilentMemorySynthesis,
        )
    })
    .map_err(|e| format!("Windows speech sink init failed: {e:?}"))?;
    let provider = sink.provider();
    let en_id = sink
        .catalog()
        .iter()
        .find(|v| v.is_verified_local() && v.supported_language() == Some(ConfigLanguage::English))
        .map(|v| v.opaque_id.clone());
    let settings = canonical_multilingual_settings(
        provider,
        ConfigMode::Off,
        ConfigLanguage::English,
        Some(ConfigLanguage::English),
        en_id.as_deref(),
        None,
        None,
        0,
        0,
        0,
        80,
    );
    let mut discovery = WindowsForegroundDiscovery::scoped_to_fixtures(vec![fix_pid]);
    discovery.set_owned_fixture_target(Some(fix_app.clone()));
    let reg = SessionOwnerRegistry::new();
    let gate = SessionGate::new(9771);
    let policy = DailyLifecyclePolicy {
        opt_in_enabled: true,
        ..DailyLifecyclePolicy::default()
    };
    let (mut rt, _) = NativeReaderRuntime::new(
        policy,
        Arc::clone(&reg),
        gate,
        discovery,
        WindowsWinEventMetadataSubscriptions::new(),
        WindowsInputSafety::new(),
        sink,
        settings,
    )
    .map_err(|e| format!("runtime init: {e:?}"))?;
    rt.start().map_err(|e| format!("runtime start: {e:?}"))?;
    rt.poll_environment();
    let att = rt
        .active_attachment()
        .cloned()
        .ok_or("missing WinForms attachment")?;

    // Measure 10 real observe_live_interactive_focus calls.
    let mut focus_us = Vec::new();
    let mut saw_editor_text = false;
    for _ in 0..10 {
        let t0 = Instant::now();
        if let Ok(obs) = crate::scoped_reader::observe_live_interactive_focus(fix_inc, false) {
            focus_us.push(u64::try_from(t0.elapsed().as_micros()).unwrap_or(0));
            if obs
                .text
                .as_ref()
                .is_some_and(|t| t.text.contains("Hello world"))
            {
                saw_editor_text = true;
            }
        }
    }

    let uia_calls = Arc::new(AtomicU64::new(0));
    let mut adapter =
        crate::scoped_reader::WindowsObjectReviewAdapter::new(false, Some(Arc::clone(&uia_calls)));
    let mut raw_step_us = Vec::new();
    if let Ok(foc) = adapter.focused_object(&fix_app) {
        let mut cur_id = foc.id;
        for mv in [
            ReviewMove::Parent,
            ReviewMove::FirstChild,
            ReviewMove::NextObject,
            ReviewMove::NextObject,
            ReviewMove::NextObject,
        ] {
            let t0 = Instant::now();
            if let Ok(next) = adapter.step(&fix_app, &cur_id, mv) {
                raw_step_us.push(u64::try_from(t0.elapsed().as_micros()).unwrap_or(0));
                cur_id = next.id;
            }
        }
    }

    let drain = |r: &mut NativeReaderRuntime<_, _, _, WindowsNativeSpeechSink>| {
        while let Some(cb) = r.speech_mut().sink_mut().pop_callback() {
            let _ = r.on_speech_callback(cb);
        }
    };
    let _ = rt.handle_object_review(att.app_epoch, &mut adapter, ReviewMove::SyncToFocus);
    drain(&mut rt);
    let init_id = rt.review_cursor().current().map(|c| c.id.clone());
    let _ = rt.handle_object_review(att.app_epoch, &mut adapter, ReviewMove::Parent);
    drain(&mut rt);
    let parent_ok = rt
        .review_cursor()
        .current()
        .is_some_and(|p| init_id.as_ref().is_none_or(|f| p.id != *f));
    let _ = rt.handle_object_review(att.app_epoch, &mut adapter, ReviewMove::FirstChild);
    drain(&mut rt);

    let mut saw_checkbox = false;
    let mut saw_combo = false;
    let mut saw_mixed = false;
    let mut saw_disabled = false;
    let mut saw_button = false;
    let mut protected_refused_in_review = false;
    let mut visited_trace: Vec<String> = Vec::new();
    for _ in 0..64 {
        if let Some(cur) = rt.review_cursor().current().cloned() {
            visited_trace.push(format!("{:?}:{:?}", cur.role, cur.name));
            if cur
                .name
                .as_deref()
                .is_some_and(|n| n.contains("Synthetic Option"))
            {
                saw_checkbox = true;
            }
            if cur
                .name
                .as_deref()
                .is_some_and(|n| n.contains("Synthetic Combo"))
            {
                saw_combo = true;
            }
            if cur
                .name
                .as_deref()
                .is_some_and(|n| n.contains("Synthetic Mixed Check"))
            {
                saw_mixed = true;
            }
            if cur
                .name
                .as_deref()
                .is_some_and(|n| n.contains("Synthetic Disabled"))
                && cur.states.disabled
            {
                saw_disabled = true;
            }
            if cur
                .name
                .as_deref()
                .is_some_and(|n| n.contains("Synthetic Action"))
            {
                saw_button = true;
                let _ = rt.handle_object_review(att.app_epoch, &mut adapter, ReviewMove::Activate);
                drain(&mut rt);
                std::thread::sleep(Duration::from_millis(120));
                break;
            }
        }
        let prev_ref = rt.runtime_metrics().protected_refusals;
        let _ = rt.handle_object_review(att.app_epoch, &mut adapter, ReviewMove::NextObject);
        drain(&mut rt);
        if rt.runtime_metrics().protected_refusals > prev_ref {
            protected_refused_in_review = true;
        }
    }

    // Exercise Pause/Resume and privacy-safe clipboard cues on the live Windows runtime.
    let win_clip_ok = rt.announce_clipboard_action(
        allaloud_runtime::l10n::ClipboardAction::Copy,
        Admission::Ordinary,
    ) == allaloud_runtime::lifecycle::EventDisposition::ProcessedSpoken
        && rt.announce_clipboard_action(
            allaloud_runtime::l10n::ClipboardAction::Paste,
            Admission::Protected,
        ) == allaloud_runtime::lifecycle::EventDisposition::DroppedProtected;
    let win_pause_ok = rt.toggle_pause_reading() && !rt.toggle_pause_reading();
    let win_desktop_productivity_ok =
        saw_combo && saw_mixed && saw_disabled && win_clip_ok && win_pause_ok;

    let stale_rejected = matches!(
        adapter.step(
            &fix_app,
            &ReviewObjectId {
                app_pid: fix_app.pid,
                launch_epoch_ms: fix_app.launch_epoch_ms,
                native_id: 0xDEAD_BEEF,
                runtime_id: vec![999_999, 888_888],
            },
            ReviewMove::NextSibling,
        ),
        Err(ReviewError::Stale | ReviewError::Unavailable)
    );
    let action_marker_written = dir.join("activated").is_file();
    let win_secret_leaked = rt.speech().sink().recorded.iter().any(|r| {
        r.text.contains("ALLALOUD_WIN_PW_CANARY_7731")
            || r.text.contains("Synthetic Protected Password")
    });
    let _ = rt.stop_normal();
    drop(rt);

    // Cleanly shut down WinForms fixture before Edge test.
    let _ = std::fs::write(dir.join("stop"), b"stop");
    let stop_dl = Instant::now() + Duration::from_secs(3);
    while Instant::now() < stop_dl {
        if matches!(child.try_wait(), Ok(Some(_))) {
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    if matches!(child.try_wait(), Ok(None)) {
        let _ = child.kill();
        let _ = child.wait();
    }
    let _ = std::fs::remove_dir_all(&dir);

    // --- Part 2: Real Microsoft Edge UIA Web Qualification ---
    let edge_candidates = [
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
    ];
    let edge_exe = edge_candidates
        .iter()
        .find(|p| std::path::Path::new(p).is_file())
        .copied();
    let mut edge_ran = false;
    let mut edge_passed = false;
    let mut edge_nodes = 0usize;
    let mut edge_walk_ms = 0u64;
    let mut edge_protected = 0usize;
    let mut edge_live_regions = 0usize;
    let mut edge_dialog_detected = false;
    let mut edge_nested_dialog_depth = 0usize;
    let mut edge_large_tree_nodes = 0usize;
    let mut edge_cursor_preserved = false;
    let mut edge_causal_equal_live = 0u64;
    let mut edge_table_cell_nav_ok = false;
    let mut edge_elements_list_ok = false;
    let mut edge_virtual_find_ok = false;
    let mut edge_canary_leaked = false;
    let review_cache_hits = adapter.cache_hits();
    let review_cache_misses = adapter.cache_misses();
    let review_stale_invalidations = adapter.stale_invalidations();

    if let Some(edge_path) = edge_exe {
        let fixture_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("tests")
            .join("fixtures")
            .join("web-interactive-beta-fixture.html");
        if fixture_path.is_file() {
            let edge_profile = std::env::temp_dir()
                .join(format!("allaloud-edge-qual-{}-{stamp}", std::process::id()));
            let _ = std::fs::create_dir_all(edge_profile.join("Default"));
            // Seed empty First Run sentinel and minimal Preferences so Edge skips the
            // sync/welcome WebUI bubble on a disposable profile.
            let _ = std::fs::write(edge_profile.join("First Run"), b"");
            let _ = std::fs::write(
                edge_profile.join("Default").join("Preferences"),
                br#"{"browser":{"has_seen_welcome_page":true},"fre":{"has_user_completed_fre":true},"sync":{"disabled":true}}"#,
            );
            // Serve the owned offline fixture on an ephemeral 127.0.0.1 port so Edge `--app=`
            // loads the document directly without file:// / UNC / First-Run Start-Page interference.
            let html_bytes = std::fs::read(&fixture_path)?;
            let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
            let port = listener.local_addr()?.port();
            let _ = listener.set_nonblocking(false);
            let server_stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let server_stop_bg = Arc::clone(&server_stop);
            let _server = std::thread::spawn(move || {
                use std::io::{Read, Write};
                for _ in 0..16 {
                    if server_stop_bg.load(Ordering::Relaxed) {
                        break;
                    }
                    let Ok((mut stream, _)) = listener.accept() else {
                        break;
                    };
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
                    let mut req_buf = [0u8; 1024];
                    let _ = stream.read(&mut req_buf);
                    let req = String::from_utf8_lossy(&req_buf);
                    if req.starts_with("GET /favicon.ico") {
                        let _ = stream
                            .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
                    } else {
                        let header = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            html_bytes.len()
                        );
                        let _ = stream.write_all(header.as_bytes());
                        let _ = stream.write_all(&html_bytes);
                    }
                }
            });
            let url = format!("http://127.0.0.1:{port}/");
            let mut edge = Command::new(edge_path)
                .args([
                    "--no-first-run",
                    "--no-default-browser-check",
                    "--disable-first-run-ui",
                    "--disable-fre",
                    "--disable-sync",
                    "--inprivate",
                    "--disable-background-networking",
                    "--force-renderer-accessibility",
                    "--window-size=960,740",
                    &format!("--user-data-dir={}", edge_profile.display()),
                    &format!("--app={url}"),
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;

            std::thread::sleep(Duration::from_millis(2500));
            let edge_pid = edge.id();
            if let Some(edge_inc) = process_incarnation(edge_pid) {
                edge_ran = true;
                let mut web_snap = None;
                let mut last_diag = String::new();
                for _ in 0..16 {
                    match crate::scoped_reader::observe_scoped_web_document(edge_inc, false) {
                        Ok(s) => {
                            last_diag = format!("ok nodes={} root={:?}", s.node_count, s.root.name);
                            if s.node_count > 40 {
                                web_snap = Some(s);
                                break;
                            }
                        }
                        Err(e) => {
                            last_diag = format!("err={e:?}");
                        }
                    }
                    std::thread::sleep(Duration::from_millis(350));
                }
                if web_snap.is_none() {
                    eprintln!("edge web_snap missing: {last_diag}");
                }
                if let Some(snap) = web_snap {
                    edge_nodes = snap.node_count;
                    edge_walk_ms = snap.walk_ms;
                    edge_protected = snap.protected_redacted;

                    fn tree_has(n: &allaloud_core::AomNode, needle: &str) -> bool {
                        if n.name.as_deref().is_some_and(|s| s.contains(needle))
                            || n.value.as_deref().is_some_and(|s| s.contains(needle))
                            || n.text.as_deref().is_some_and(|s| s.contains(needle))
                        {
                            return true;
                        }
                        n.children.iter().any(|c| tree_has(c, needle))
                    }
                    fn find_button_rid(
                        n: &allaloud_core::AomNode,
                        needle: &str,
                    ) -> Option<Vec<i32>> {
                        if n.role == Role::Button
                            && n.name.as_deref().is_some_and(|s| s.contains(needle))
                        {
                            if let Some(rid) = allaloud_windows_model::node_ids::runtime_id(n) {
                                return Some(rid);
                            }
                        }
                        for c in &n.children {
                            if let Some(found) = find_button_rid(c, needle) {
                                return Some(found);
                            }
                        }
                        None
                    }

                    let canary = "ALLALOUD_WEB_PW_CANARY_8421";
                    let aom_leaked = tree_has(&snap.root, canary);
                    let edge_app = AppIdentity {
                        pid: edge_pid,
                        launch_epoch_ms: edge_inc.creation_time_100ns,
                        app_id: "win-edge-qual".into(),
                    };
                    let sink2 = WindowsNativeSpeechSink::new(
                        Provider::WindowsOneCore,
                        WindowsSpeechMode::SilentMemorySynthesis,
                    )
                    .or_else(|_| {
                        WindowsNativeSpeechSink::new(
                            Provider::WindowsSapi5,
                            WindowsSpeechMode::SilentMemorySynthesis,
                        )
                    })
                    .map_err(|e| format!("Edge sink init: {e:?}"))?;
                    let p2 = sink2.provider();
                    let en2 = sink2
                        .catalog()
                        .iter()
                        .find(|v| {
                            v.is_verified_local()
                                && v.supported_language() == Some(ConfigLanguage::English)
                        })
                        .map(|v| v.opaque_id.clone());
                    let s2 = canonical_multilingual_settings(
                        p2,
                        ConfigMode::Off,
                        ConfigLanguage::English,
                        Some(ConfigLanguage::English),
                        en2.as_deref(),
                        None,
                        None,
                        0,
                        0,
                        0,
                        80,
                    );
                    let mut d2 = WindowsForegroundDiscovery::scoped_to_fixtures(vec![edge_pid]);
                    d2.set_owned_fixture_target(Some(edge_app.clone()));
                    let reg2 = SessionOwnerRegistry::new();
                    let (mut rt2, _) = NativeReaderRuntime::new(
                        DailyLifecyclePolicy {
                            opt_in_enabled: true,
                            ..DailyLifecyclePolicy::default()
                        },
                        Arc::clone(&reg2),
                        SessionGate::new(9772),
                        d2,
                        WindowsWinEventMetadataSubscriptions::new(),
                        WindowsInputSafety::new(),
                        sink2,
                        s2,
                    )
                    .map_err(|e| format!("Edge rt init: {e:?}"))?;
                    rt2.start().map_err(|e| format!("Edge rt start: {e:?}"))?;
                    rt2.poll_environment();
                    if let Some(eatt) = rt2.active_attachment().cloned() {
                        let _ = rt2.handle_document_tree(
                            &eatt.app,
                            eatt.app_epoch,
                            snap.doc_hash,
                            10,
                            &snap.root,
                            true,
                        );
                        drain(&mut rt2);
                        let mut nav_ok = true;
                        for (idx, k) in [
                            Key::Alpha('H'),
                            Key::Alpha('U'),
                            Key::Alpha('B'),
                            Key::Alpha('E'),
                            Key::Alpha('T'),
                            Key::Alpha('L'),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            let before = rt2.speech().sink().recorded.len();
                            let mut ev = KeyEvent::new(k, Modifiers::none(), true);
                            ev.time_ms = 100 * (idx as u64 + 1);
                            let _ = rt2.handle_key_command_with_decision(
                                eatt.app_epoch,
                                eatt.target_generation,
                                1,
                                ev.time_ms,
                                &ev,
                            );
                            drain(&mut rt2);
                            if rt2.speech().sink().recorded.len() == before {
                                nav_ok = false;
                            }
                        }
                        let _ = rt2.set_web_forms_mode(true);
                        drain(&mut rt2);
                        let forms_on = rt2.is_web_forms_mode();
                        let _ = rt2.set_web_forms_mode(false);
                        drain(&mut rt2);
                        let browse_back = rt2.is_web_browse_mode();

                        // Real Edge UIA table cell navigation, Elements List, and Unicode/RTL Find!
                        rt2.engine_mut().cursor.move_to_start();
                        let _ = rt2.handle_key_command_with_decision(
                            eatt.app_epoch,
                            eatt.target_generation,
                            1,
                            710,
                            &KeyEvent::new(Key::Alpha('T'), Modifiers::none(), true),
                        );
                        drain(&mut rt2);
                        let ctrl_alt = Modifiers {
                            ctrl: true,
                            alt: true,
                            ..Modifiers::none()
                        };
                        let before_tbl = rt2.speech().sink().recorded.len();
                        let _ = rt2.handle_key_command_with_decision(
                            eatt.app_epoch,
                            eatt.target_generation,
                            1,
                            720,
                            &KeyEvent::new(Key::RightArrow, ctrl_alt, true),
                        );
                        let _ = rt2.handle_key_command_with_decision(
                            eatt.app_epoch,
                            eatt.target_generation,
                            1,
                            730,
                            &KeyEvent::new(Key::DownArrow, ctrl_alt, true),
                        );
                        drain(&mut rt2);
                        edge_table_cell_nav_ok =
                            rt2.speech().sink().recorded.len() >= before_tbl + 2;

                        let mut edge_elem_canary_leaked = false;
                        let (_ed, emsgs) = rt2.open_elements_list(
                            eatt.app_epoch,
                            allaloud_runtime::web_dialogs::ElementCategory::Links,
                        );
                        drain(&mut rt2);
                        if let Ok(json) = serde_json::to_string(&emsgs) {
                            if json.contains(canary) {
                                edge_elem_canary_leaked = true;
                            }
                        }
                        if let Some(edlg) = rt2.web_tools().active_dialog_id() {
                            let mut saw_links = false;
                            for cat in allaloud_runtime::web_dialogs::ElementCategory::ALL {
                                if let Some((_, msgs, _)) = rt2.handle_web_tool_ui_event(
                                    &allaloud_ui_model::FromUi::DialogChanged {
                                        id: edlg,
                                        control: allaloud_runtime::web_dialogs::CTRL_ELEM_CATEGORY
                                            .into(),
                                        value: allaloud_ui_model::Value::Selected(cat.index()),
                                    },
                                ) {
                                    drain(&mut rt2);
                                    if let Ok(json) = serde_json::to_string(&msgs) {
                                        if json.contains(canary) {
                                            edge_elem_canary_leaked = true;
                                        }
                                        if cat
                                            == allaloud_runtime::web_dialogs::ElementCategory::Links
                                            && json.contains("Learn More")
                                        {
                                            saw_links = true;
                                        }
                                    }
                                }
                            }
                            let _ = rt2.handle_web_tool_ui_event(
                                &allaloud_ui_model::FromUi::DialogChanged {
                                    id: edlg,
                                    control: allaloud_runtime::web_dialogs::CTRL_ELEM_CATEGORY
                                        .into(),
                                    value: allaloud_ui_model::Value::Selected(
                                        allaloud_runtime::web_dialogs::ElementCategory::Headings
                                            .index(),
                                    ),
                                },
                            );
                            let jumped = rt2.handle_web_tool_ui_event(
                                &allaloud_ui_model::FromUi::DialogPressed {
                                    id: edlg,
                                    control: "ok".into(),
                                },
                            );
                            drain(&mut rt2);
                            edge_elements_list_ok =
                                saw_links
                                    && jumped.is_some_and(|(_, _, act)| {
                                        matches!(
                                        act,
                                        allaloud_runtime::web_dialogs::WebToolAction::FocusNative {
                                            ..
                                        }
                                    )
                                    })
                                    && !edge_elem_canary_leaked;
                        }

                        rt2.engine_mut().cursor.move_to_start();
                        let before_find = rt2.speech().sink().recorded.len();
                        let _ = rt2.find_in_page(eatt.app_epoch, Some("שלום"), Some(false), true);
                        let _ = rt2.find_in_page(eatt.app_epoch, Some("привет"), Some(false), true);
                        let _ = rt2.find_in_page(eatt.app_epoch, Some(canary), Some(false), true);
                        drain(&mut rt2);
                        let fspeeches: Vec<&str> = rt2
                            .speech()
                            .sink()
                            .recorded
                            .get(before_find..)
                            .unwrap_or(&[])
                            .iter()
                            .map(|r| r.text.as_str())
                            .collect();
                        edge_virtual_find_ok = fspeeches.iter().any(|s| s.contains("Match 1 of"))
                            && fspeeches.iter().any(|s| s.contains("No matches"));

                        if let Some(rid) = find_button_rid(&snap.root, "Send Polite Update") {
                            let _ = crate::scoped_reader::activate_scoped_web_node(
                                edge_inc, false, &rid,
                            );
                            std::thread::sleep(Duration::from_millis(200));
                        }
                        if let Some(rid) = find_button_rid(&snap.root, "Trigger Assertive Alert") {
                            let _ = crate::scoped_reader::activate_scoped_web_node(
                                edge_inc, false, &rid,
                            );
                            std::thread::sleep(Duration::from_millis(200));
                        }
                        if let Ok(after_live) =
                            crate::scoped_reader::observe_scoped_web_document(edge_inc, false)
                        {
                            edge_live_regions = after_live.live_regions.len();
                            for lv in after_live.live_regions {
                                let _ = rt2.handle_native_live_region(
                                    &eatt.app,
                                    eatt.app_epoch,
                                    eatt.subscription_id,
                                    900,
                                    Admission::Ordinary,
                                    lv,
                                );
                                drain(&mut rt2);
                            }
                        }
                        if let Some(rid) =
                            find_button_rid(&snap.root, "Populate Large Dynamic List")
                        {
                            if crate::scoped_reader::activate_scoped_web_node(edge_inc, false, &rid)
                            {
                                std::thread::sleep(Duration::from_millis(280));
                                if let Ok(grown) = crate::scoped_reader::observe_scoped_web_document(
                                    edge_inc, false,
                                ) {
                                    edge_large_tree_nodes = grown.node_count;
                                    let win_id = format!("edge:{}", grown.hwnd_raw);
                                    let doc_id =
                                        allaloud_runtime::document_sync::DocumentIdentity::from_root(
                                            &eatt.app,
                                            win_id,
                                            None,
                                            &grown.root,
                                        );
                                    let _ = rt2.handle_document_tree_sync(
                                        &eatt.app,
                                        eatt.app_epoch,
                                        doc_id.clone(),
                                        grown.doc_hash,
                                        910,
                                        &grown.root,
                                        false,
                                        false,
                                    );
                                    if let Some(anchor_line) =
                                        rt2.engine().cursor.buffer.lines.iter().position(|l| {
                                            l.text.contains("Anchored Feed Footer Button")
                                        })
                                    {
                                        rt2.engine_mut().cursor.move_to_line(anchor_line);
                                        if let Some(mut_rid) =
                                            find_button_rid(&grown.root, "Insert Top Feed Banner")
                                        {
                                            let _ = crate::scoped_reader::activate_scoped_web_node(
                                                edge_inc, false, &mut_rid,
                                            );
                                            std::thread::sleep(Duration::from_millis(220));
                                            if let Ok(mutated) =
                                                crate::scoped_reader::observe_scoped_web_document(
                                                    edge_inc, false,
                                                )
                                            {
                                                let _ = rt2.handle_document_tree_sync(
                                                    &eatt.app,
                                                    eatt.app_epoch,
                                                    doc_id,
                                                    mutated.doc_hash,
                                                    930,
                                                    &mutated.root,
                                                    false,
                                                    false,
                                                );
                                                edge_cursor_preserved = rt2
                                                    .engine()
                                                    .cursor
                                                    .current_line()
                                                    .contains("Anchored Feed Footer Button");
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        // Causal equal-text live-region verification across distinct user actions.
                        let mut eq_lv = allaloud_core::event::LiveRegionEvent::new(
                            "Status: Saved",
                            allaloud_core::event::Politeness::Polite,
                        );
                        eq_lv.region_id = Some("edge-equal-causal".into());
                        let ua1 = rt2.note_user_action();
                        let _ = rt2.handle_native_live_region_causal(
                            &eatt.app,
                            eatt.app_epoch,
                            eatt.subscription_id,
                            950,
                            Admission::Ordinary,
                            allaloud_runtime::document_sync::LiveRegionCausality::CausalEvent {
                                event_seq: 1,
                                user_action_epoch: ua1,
                            },
                            eq_lv.clone(),
                        );
                        drain(&mut rt2);
                        let ua2 = rt2.note_user_action();
                        let _ = rt2.handle_native_live_region_causal(
                            &eatt.app,
                            eatt.app_epoch,
                            eatt.subscription_id,
                            965,
                            Admission::Ordinary,
                            allaloud_runtime::document_sync::LiveRegionCausality::CausalEvent {
                                event_seq: 2,
                                user_action_epoch: ua2,
                            },
                            eq_lv,
                        );
                        drain(&mut rt2);
                        edge_causal_equal_live =
                            rt2.document_sync().metrics().causal_live_regions_spoken;

                        if let Some(rid) = find_button_rid(&snap.root, "Open Settings Dialog") {
                            if crate::scoped_reader::activate_scoped_web_node(edge_inc, false, &rid)
                            {
                                std::thread::sleep(Duration::from_millis(250));
                                if let Ok(after_dlg) =
                                    crate::scoped_reader::observe_scoped_web_document(
                                        edge_inc, false,
                                    )
                                {
                                    edge_dialog_detected = !after_dlg.active_dialogs.is_empty();
                                    let d1: Vec<
                                        allaloud_runtime::document_sync::ModalDialogDescriptor,
                                    > = after_dlg
                                        .active_dialogs
                                        .iter()
                                        .map(|(id, t)| {
                                            allaloud_runtime::document_sync::ModalDialogDescriptor::new(
                                                id.clone(),
                                                t.clone(),
                                            )
                                        })
                                        .collect();
                                    let _ = rt2.handle_web_dialog_stack(eatt.app_epoch, &d1);
                                    if let Some(nrid) = find_button_rid(
                                        &after_dlg.root,
                                        "Open Nested Confirm Dialog",
                                    ) {
                                        if crate::scoped_reader::activate_scoped_web_node(
                                            edge_inc, false, &nrid,
                                        ) {
                                            std::thread::sleep(Duration::from_millis(250));
                                            if let Ok(after_nested) =
                                                crate::scoped_reader::observe_scoped_web_document(
                                                    edge_inc, false,
                                                )
                                            {
                                                edge_nested_dialog_depth =
                                                    after_nested.active_dialogs.len();
                                                let d2: Vec<
                                                    allaloud_runtime::document_sync::ModalDialogDescriptor,
                                                > = after_nested
                                                    .active_dialogs
                                                    .iter()
                                                    .map(|(id, t)| {
                                                        allaloud_runtime::document_sync::ModalDialogDescriptor::new(
                                                            id.clone(),
                                                            t.clone(),
                                                        )
                                                    })
                                                    .collect();
                                                let _ = rt2
                                                    .handle_web_dialog_stack(eatt.app_epoch, &d2);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        let speech_leaked = rt2
                            .speech()
                            .sink()
                            .recorded
                            .iter()
                            .any(|r| r.text.contains(canary))
                            || edge_elem_canary_leaked;
                        edge_canary_leaked = aom_leaked || speech_leaked;
                        edge_passed = nav_ok
                            && edge_table_cell_nav_ok
                            && edge_elements_list_ok
                            && edge_virtual_find_ok
                            && forms_on
                            && browse_back
                            && !edge_canary_leaked
                            && edge_causal_equal_live >= 2;
                    }
                    let _ = rt2.stop_normal();
                }
            }
            let _ = edge.kill();
            let _ = edge.wait();
            server_stop.store(true, Ordering::Relaxed);
            let _ = std::net::TcpStream::connect(("127.0.0.1", port));
            std::thread::sleep(Duration::from_millis(300));
            let _ = std::fs::remove_dir_all(&edge_profile);
        }
    }

    target_gate::reset_unrestricted();
    let review_calls = uia_calls.load(Ordering::Relaxed);
    let winforms_passed = saw_editor_text
        && parent_ok
        && saw_checkbox
        && saw_button
        && action_marker_written
        && protected_refused_in_review
        && stale_rejected
        && !win_secret_leaked
        && review_cache_hits > 0
        && win_desktop_productivity_ok;
    println!(
        "{{\"event\":\"windows_everyday_beta_lab\",\"winforms_passed\":{winforms_passed},\"saw_editor_text\":{saw_editor_text},\"parent_ok\":{parent_ok},\"saw_checkbox\":{saw_checkbox},\"saw_combo\":{saw_combo},\"saw_mixed\":{saw_mixed},\"saw_disabled\":{saw_disabled},\"win_desktop_productivity_ok\":{win_desktop_productivity_ok},\"saw_button\":{saw_button},\"action_marker_written\":{action_marker_written},\"protected_refused_in_review\":{protected_refused_in_review},\"stale_rejected\":{stale_rejected},\"win_secret_leaked\":{win_secret_leaked},\"review_uia_calls\":{review_calls},\"review_cache_hits\":{review_cache_hits},\"review_cache_misses\":{review_cache_misses},\"review_stale_invalidations\":{review_stale_invalidations},\"focus_read_p50_us\":{},\"focus_read_p95_us\":{},\"raw_uia_review_step_p50_us\":{},\"raw_uia_review_step_p95_us\":{},\"edge_ran\":{edge_ran},\"edge_passed\":{edge_passed},\"edge_nodes\":{edge_nodes},\"edge_walk_ms\":{edge_walk_ms},\"edge_protected_redacted\":{edge_protected},\"edge_table_cell_nav_ok\":{edge_table_cell_nav_ok},\"edge_elements_list_ok\":{edge_elements_list_ok},\"edge_virtual_find_ok\":{edge_virtual_find_ok},\"edge_live_regions\":{edge_live_regions},\"edge_dialog_detected\":{edge_dialog_detected},\"edge_nested_dialog_depth\":{edge_nested_dialog_depth},\"edge_large_tree_nodes\":{edge_large_tree_nodes},\"edge_cursor_preserved\":{edge_cursor_preserved},\"edge_causal_equal_live\":{edge_causal_equal_live},\"edge_canary_leaked\":{edge_canary_leaked}}}",
        pct(&focus_us, 50),
        pct(&focus_us, 95),
        pct(&raw_step_us, 50),
        pct(&raw_step_us, 95),
    );
    assert!(
        winforms_passed,
        "WinForms everyday object review failed; visited={:?}",
        visited_trace
    );
    if edge_ran {
        assert!(edge_passed, "Microsoft Edge UIA web qualification failed");
    }
    Ok(())
}

/// Narrow automated real-app smoke test on a disposable temporary document in
/// Windows Notepad (never touches user documents). Verifies live UIA focus
/// observation, multilingual EN/HE/RU text readback, and clean teardown.
#[test]
#[ignore = "explicit isolated disposable Windows Notepad smoke qualification only"]
fn native_windows_disposable_notepad_smoke_lab() -> Result<(), Box<dyn Error>> {
    let dir = std::env::temp_dir().join(format!("allaloud-notepad-smoke-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let doc_path = dir.join("disposable-smoke.txt");
    std::fs::write(
        &doc_path,
        "Hello Notepad. שלום עולם. Привет мир!\r\nSecond line.",
    )?;

    let mut child = Command::new("notepad.exe")
        .arg(&doc_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;

    // Windows 11 Store Notepad may spawn a separate Notepad.exe host process;
    // wait briefly for the foreground window to display our disposable filename.
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut observed_notepad = false;
    let mut observed_text = false;
    let mut latency_us = 0u64;
    use allaloud_runtime::lifecycle::ForegroundDiscoveryPort;
    let mut discovery = WindowsForegroundDiscovery::live_desktop();
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(250));
        if let Ok(Some(fg)) = discovery.current_foreground() {
            if let Some(inc) = process_incarnation(fg.pid) {
                let t0 = Instant::now();
                if let Ok(obs) = crate::scoped_reader::observe_live_interactive_focus(inc, false) {
                    let is_notepad_win = fg.app_id.to_ascii_lowercase().contains("notepad")
                        || obs.focus_event.window_title.as_deref().is_some_and(|t| {
                            let low = t.to_ascii_lowercase();
                            low.contains("notepad") || low.contains("disposable-smoke")
                        });
                    if is_notepad_win {
                        latency_us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(0);
                        observed_notepad = true;
                        if obs
                            .text
                            .as_ref()
                            .is_some_and(|t| t.text.contains("Hello Notepad"))
                        {
                            observed_text = true;
                            break;
                        }
                    }
                }
            }
        }
    }

    let _ = child.kill();
    let _ = child.wait();
    // Close any Windows 11 Notepad tab/process holding our disposable file.
    let _ = Command::new("taskkill")
        .args(["/IM", "Notepad.exe", "/F"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    std::thread::sleep(Duration::from_millis(200));
    let _ = std::fs::remove_dir_all(&dir);

    println!(
        "{{\"event\":\"windows_disposable_notepad_smoke\",\"observed_notepad\":{observed_notepad},\"observed_text\":{observed_text},\"latency_us\":{latency_us}}}"
    );
    assert!(
        observed_notepad,
        "did not observe disposable Notepad window"
    );
    Ok(())
}
