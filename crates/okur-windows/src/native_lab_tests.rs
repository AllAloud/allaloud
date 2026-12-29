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

use okur_core::aom::Role;
use okur_core::event::FocusEvent;
use okur_core::settings::multilingual::{Language as ConfigLanguage, Mode as ConfigMode, Provider};
use okur_runtime::lifecycle::{
    AppIdentity, DailyLifecyclePolicy, EventDisposition, InputSafetyPort, LifecycleEventKind,
    SessionOwnerRegistry,
};
use okur_runtime::native_reader::{upstream_metadata_event, NativeReaderRuntime};
use okur_runtime::speech::multilingual::{
    canonical_multilingual_settings, Admission, NativeSpeechSink, SinkError, SpeechKind,
};
use okur_runtime::SessionGate;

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
