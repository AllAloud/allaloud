//! Isolated LAB-P02 Windows qualification against approved W2 84f38197.
//! Private synthetic WinForms button only. No desktop-wide handler, keyboard
//! hook, legacy converter, real-user permission claim, or acoustic proof.
use super::{exact_top, Browser, FIXTURE_BROWSER_LOCK};
use crate::native_context::{NativeNotificationOrigin, NativeObservationLifetime};
use okur_core::event::{AccessibilityEvent, Politeness};
use okur_core::semantic_contract::*;
use okur_core::settings::{KeyboardSettings, Synthesizer};
use okur_runtime::command_admission::CommandAdmission;
use okur_runtime::command_profile::CommandProfile;
use okur_runtime::events::{
    notification_output::IsolatedNotificationReduction, LiveContext, LiveEnvelope, ProviderHealth,
};
use okur_runtime::speech::{output_port::*, TtsManager};
use okur_runtime::synthesizer::{SynthesizerFactory, TtsEngine, TtsError, VoiceInfo};
use okur_runtime::EventSink;
use std::{
    process::{Command, Stdio},
    sync::{atomic::AtomicBool, Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetForegroundWindow, GetWindowThreadProcessId, GA_ROOT,
};
use xa11y_windows::uia_notification_fixture::{ScopedNotification, ScopedNotificationRegistration};

const TEXT: &str = "Synthetic upload completed";
fn fail(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}

struct Pending {
    capture: ObservationCapture,
    origin: NativeNotificationOrigin,
    metadata: LiveMetadata,
    generation: u64,
    epoch: u64,
    clock_start: Instant,
}
struct Delivered {
    capture: ObservationCapture,
    origin: NativeNotificationOrigin,
    metadata: LiveMetadata,
}
#[derive(Default)]
struct Slot {
    pending: Option<Pending>,
    delivered: Option<Delivered>,
}
struct OwnedNotificationHandler {
    sink: EventSink,
    slot: Arc<Mutex<Slot>>,
}
impl OwnedNotificationHandler {
    fn receive(&self, notification: ScopedNotification<'_>) {
        // No new capture ticket, content queue or post-dequeue authority.
        // Never retry an ambiguous delivery or wait on another owner.
        let result = (|| -> Result<(), String> {
            if self.sink.is_closed() {
                return Err("retired fixture".into());
            }
            let pending = {
                let mut slot = self.slot.try_lock().map_err(fail)?;
                slot.pending
                    .take()
                    .ok_or("unexpected duplicate native callback")?
            };
            let observed_at = MonoInstant {
                clock: ClockId::FIRST,
                nanos: u64::try_from(pending.clock_start.elapsed().as_nanos())
                    .map_err(fail)?
                    .max(1),
            };
            pending.origin.validate().map_err(fail)?;
            notification.verify_source()?;
            pending.origin.validate().map_err(fail)?;
            let text = notification.copy_exact_text(TEXT)?;
            let metadata = LiveMetadata {
                observed_at,
                enqueued_at: MonoInstant {
                    clock: ClockId::FIRST,
                    nanos: u64::try_from(pending.clock_start.elapsed().as_nanos())
                        .map_err(fail)?
                        .max(1),
                },
                ..pending.metadata
            };
            let envelope = LiveEnvelope::new(
                pending.generation,
                metadata,
                AccessibilityEvent::AppNotification {
                    text,
                    politeness: Politeness::Assertive,
                    app: None,
                },
            )
            .map_err(fail)?;
            let lease = self
                .sink
                .live_lease(metadata.source.provider.ok_or("provider absent")?)
                .ok_or("original lease absent")?;
            if lease.generation != pending.generation {
                return Err("generation changed".into());
            }
            pending.origin.validate().map_err(fail)?;
            // Publish the ticket in a single ownership slot before waking
            // the sole C1 reducer. No text is retained in this slot.
            {
                let mut slot = self.slot.try_lock().map_err(fail)?;
                if slot.delivered.is_some() {
                    return Err("previous ticket not drained".into());
                }
                slot.delivered = Some(Delivered {
                    capture: pending.capture,
                    origin: pending.origin,
                    metadata,
                });
            }
            if !matches!(
                self.sink
                    .send_live(envelope, &lease.context.resolved, Some(pending.epoch)),
                Admission::Accepted(_)
            ) {
                return Err("native notification admission rejected".into());
            }
            Ok(())
        })();
        if let Err(error) = result {
            eprintln!("synthetic native notification: {error}");
            self.sink.fault("owned notification delivery uncertain");
        }
    }
}

struct Registration {
    native: ScopedNotificationRegistration,
    lifetime: NativeObservationLifetime,
}
impl Registration {
    fn close(&mut self) -> Result<(), String> {
        self.lifetime.retire();
        self.native.close()
    }
}
impl Drop for Registration {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

struct Recording(Arc<Mutex<Vec<String>>>);
impl SynthesizerFactory for Recording {
    fn make(&self, _: Synthesizer) -> Result<Box<dyn TtsEngine>, TtsError> {
        Ok(Box::new(Self(self.0.clone())))
    }
}
impl TtsEngine for Recording {
    fn name(&self) -> &str {
        "Owned notification recording fixture"
    }
    fn speak(&mut self, text: &str, interrupt: bool) -> Result<(), TtsError> {
        if interrupt {
            return Err(TtsError::SynthesisFailed("unexpected interrupt".into()));
        }
        self.0
            .lock()
            .map_err(|_| TtsError::InitFailed("fixture".into()))?
            .push(text.to_owned());
        Ok(())
    }
    fn stop(&mut self) -> Result<(), TtsError> {
        Ok(())
    }
    fn pause(&mut self) -> Result<(), TtsError> {
        Ok(())
    }
    fn resume(&mut self) -> Result<(), TtsError> {
        Ok(())
    }
    fn set_rate(&mut self, _: i32) -> Result<(), TtsError> {
        Ok(())
    }
    fn get_rate(&self) -> i32 {
        0
    }
    fn set_volume(&mut self, _: u16) -> Result<(), TtsError> {
        Ok(())
    }
    fn get_volume(&self) -> u16 {
        100
    }
    fn is_speaking(&self) -> bool {
        false
    }
    fn get_voices(&self) -> Vec<VoiceInfo> {
        Vec::new()
    }
    fn set_voice(&mut self, _: &str) -> Result<(), TtsError> {
        Ok(())
    }
    fn wait_until_done(&mut self, _: u32) -> Result<(), TtsError> {
        Ok(())
    }
}

#[test]
fn native_independent_equal_notifications_through_shared_reducer() -> Result<(), String> {
    let _serial = FIXTURE_BROWSER_LOCK.lock().map_err(|_| "fixture lock")?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(fail)?
        .block_on(run_owned_notifications())
}

async fn run_owned_notifications() -> Result<(), String> {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(fail)?
        .as_nanos();
    let title = format!("AllAloud-Notification-{}-{nonce}", std::process::id());
    let directory = std::env::temp_dir().join(&title);
    std::fs::create_dir(&directory).map_err(fail)?;
    let mut fixture = Browser {
        process: None,
        directory,
    };
    // The fixture exclusively owns these paths. No real user input.
    let dir = fixture.directory.to_string_lossy().replace('\'', "''");
    let body = r#"
$ErrorActionPreference='Stop'
# Windows PowerShell targets an older .NET Framework. Opt this disposable
# provider process into the documented 4.8 accessibility behavior BEFORE
# loading WinForms; no changes to system or other application settings.
foreach($suffix in @('','.2','.3')){
  [AppContext]::SetSwitch(('Switch.UseLegacyAccessibilityFeatures'+$suffix),$false)
}
Add-Type -AssemblyName System.Windows.Forms
$form=[Windows.Forms.Form]::new()
$form.Text='__TITLE__'
# Private synthetic form only, in the existing hosted fixture. Do not
# inject keys, activate other windows or bypass the foreground check.
$form.TopMost=$true
$form.StartPosition='CenterScreen'
$button=[Windows.Forms.Button]::new()
$button.Text='Synthetic notification source'
$button.Dock='Fill'
$form.Controls.Add($button)
$dir='__DIR__'
$timer=[Windows.Forms.Timer]::new()
$timer.Interval=15
$tick={
  $trigger=Join-Path $dir 'trigger'
  if(Test-Path -LiteralPath $trigger){
    $serial=[IO.File]::ReadAllText($trigger)
    Remove-Item -LiteralPath $trigger
    if($serial -notin @('1','2')){
      [IO.File]::WriteAllText((Join-Path $dir 'failed'),'invalid synthetic trigger')
      return
    }
    [IO.File]::WriteAllText((Join-Path $dir ('consumed-'+$serial)),'yes')
    try {
      $raised=$button.AccessibilityObject.RaiseAutomationNotification(
        [Windows.Forms.Automation.AutomationNotificationKind]::ActionCompleted,
        [Windows.Forms.Automation.AutomationNotificationProcessing]::ImportantMostRecent,
        'Synthetic upload completed')
      [IO.File]::WriteAllText((Join-Path $dir ('raised-'+$serial)),[string]$raised)
      if(-not $raised){ [IO.File]::WriteAllText((Join-Path $dir 'failed'),'raise returned false') }
    } catch {
      [IO.File]::WriteAllText((Join-Path $dir 'failed'),'native raise exception')
    }
  }
}.GetNewClosure()
$timer.Add_Tick($tick)
$shown={
  $form.BringToFront(); $form.Activate(); [void]$button.Focus()
  [IO.File]::WriteAllText((Join-Path $dir 'ready'),[string]$button.Handle.ToInt64())
  $timer.Start()
}.GetNewClosure()
$form.Add_Shown($shown)
[void]$form.ShowDialog()
"#
    .replace("__TITLE__", &title)
    .replace("__DIR__", &dir);
    let child = Command::new("powershell.exe")
        .args(["-NoProfile", "-STA", "-NonInteractive", "-Command"])
        .arg(body)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(fail)?;
    let pid = child.id();
    fixture.process = Some(child);
    let title_units: Vec<u16> = title.encode_utf16().collect();
    let deadline = Instant::now() + Duration::from_secs(30);
    let (mut window_seen, mut marker_seen, mut foreground_seen, mut button_seen) =
        (false, false, false, false);
    let (window, button) = loop {
        if Instant::now() >= deadline {
            return Err(format!("owned notification UI readiness timed out: window={window_seen} marker={marker_seen} foreground={foreground_seen} button={button_seen}"));
        }
        if fixture
            .process
            .as_mut()
            .ok_or("fixture process")?
            .try_wait()
            .map_err(fail)?
            .is_some()
        {
            return Err("owned notification UI exited".into());
        }
        let window = exact_top(pid, &title_units);
        let marker = std::fs::read_to_string(fixture.directory.join("ready"));
        window_seen |= window.is_some();
        marker_seen |= marker.is_ok();
        if let (Some(window), Ok(handle)) = (window, marker) {
            if let Ok(handle) = handle.parse::<isize>() {
                let button = HWND(handle as *mut core::ffi::c_void);
                let mut actual_pid = 0;
                // SAFETY: read-only owned fixture window identity.
                let foreground = unsafe { GetForegroundWindow() } == window;
                let button_owned = unsafe { GetAncestor(button, GA_ROOT) } == window
                    && unsafe { GetWindowThreadProcessId(button, Some(&mut actual_pid)) } != 0
                    && actual_pid == pid;
                foreground_seen |= foreground;
                button_seen |= button_owned;
                if foreground && button_owned {
                    break (window, button);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let _apartment = crate::com::Mta::enter().map_err(fail)?;
    let mut reducer = IsolatedNotificationReduction::new(|| {});
    let sink = reducer.sink().clone();
    let scope = Scope {
        session: SessionId::FIRST,
        provider: Some(ProviderInstanceId::FIRST),
        process: Some(ProcessIncarnation::FIRST),
        window: Some(WindowIncarnation::FIRST),
        root: Some(RootIncarnation::FIRST),
        document: None,
        focus: Some(FocusGeneration::FIRST),
    };
    let object = ObjectRef {
        scope: ObjectScope {
            session: scope.session,
            provider: ProviderInstanceId::FIRST,
            process: ProcessIncarnation::FIRST,
            window: WindowIncarnation::FIRST,
            root: scope.root,
            generation: ObjectGeneration::FIRST,
        },
        token: ObjectToken::FIRST,
    };
    // Synthetic ordinary permission is limited to this known private button.
    let context = LiveContext {
        resolved: ScopeState {
            scope,
            object: Some(object),
            revision: Some(RevisionRef {
                object,
                revision: Revision::FIRST,
            }),
            text_revision: None,
        },
        permission: Permission::Granted,
        sensitivity: Sensitivity::Ordinary,
        editable: Fact::Known(false),
        health: ProviderHealth::Healthy,
    };
    let source = SourceRef {
        session: scope.session,
        provider: scope.provider,
        source: SourceId::FIRST,
    };
    let generation = sink.publish_live_contexts(0, &[context]).map_err(fail)?;
    sink.register_live_source(generation, source)
        .map_err(fail)?;
    let profile = CommandProfile::inherited(1, KeyboardSettings::default()).map_err(fail)?;
    let admission = CommandAdmission::new(sink.clone(), profile).map_err(fail)?;
    let route = Route {
        backend_revision: 1,
        settings_revision: 1,
    };
    let port = OutputPort::new(admission, scope.session, route).map_err(fail)?;
    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut manager =
        TtsManager::new(Arc::new(Recording(calls.clone())), Synthesizer::Auto).map_err(fail)?;
    let slot = Arc::new(Mutex::new(Slot::default()));
    let lifetime = NativeObservationLifetime::new(Arc::new(AtomicBool::new(false)), sink.clone());
    let handler = OwnedNotificationHandler {
        sink: sink.clone(),
        slot: slot.clone(),
    };
    let native =
        ScopedNotificationRegistration::open(button, pid, move |event| handler.receive(event))?;
    let mut registration = Registration { native, lifetime };
    if !registration.lifetime.mark_ready() {
        return Err("original registration not ready".into());
    }
    let initial_ingress = sink.ingress_bytes().ok_or("ingress accounting")?.0;
    let started = Instant::now();
    let mut sequence = SourceSequence::FIRST;
    let mut tags = Vec::new();
    for serial in 1..=2 {
        // Before the actual event emission, not reconstructed on callback or dequeue.
        assert_eq!(
            sink.publish_live_contexts(generation, &[context])
                .map_err(fail)?,
            generation
        );
        let ticket = port.health_ticket().map_err(fail)?;
        port.report_health(
            ticket,
            HealthEvidence::SelectedUsable {
                observed_at: Instant::now(),
            },
        )
        .map_err(fail)?;
        let origin = NativeNotificationOrigin::capture(
            registration.lifetime.ticket().map_err(fail)?,
            window,
            pid,
        )
        .map_err(fail)?;
        let original_preparation_deadline = Instant::now() + OUTPUT_HEALTH_LEASE;
        let capture = port.begin_observation(source, sequence).map_err(fail)?;
        let instant = MonoInstant {
            clock: ClockId::FIRST,
            nanos: u64::try_from(started.elapsed().as_nanos())
                .map_err(fail)?
                .max(1),
        };
        let metadata = LiveMetadata {
            schema: LIVE_VERSION,
            source,
            source_seq: sequence,
            scope,
            matching: ScopeMatch::ObjectRevision,
            observed_at: instant,
            enqueued_at: instant,
            causal: None,
            target: context.resolved.object,
            revision: context.resolved.revision,
            text_revision: None,
            sensitivity: Sensitivity::Ordinary,
        };
        let epoch = sink.document_epoch().current();
        {
            let mut entry = slot.lock().map_err(fail)?;
            assert!(entry.pending.is_none() && entry.delivered.is_none());
            entry.pending = Some(Pending {
                capture,
                origin,
                metadata,
                generation,
                epoch,
                clock_start: started,
            });
        }
        // The private source uses exactly one immutable trigger at a time.
        // Its journal contains only fixture action/raise status, not text.
        let staging = fixture.directory.join("trigger-staged");
        std::fs::write(&staging, serial.to_string()).map_err(fail)?;
        std::fs::rename(&staging, fixture.directory.join("trigger")).map_err(fail)?;
        let receipt = match tokio::time::timeout(Duration::from_secs(2), reducer.next()).await {
            Ok(Ok(Some(receipt))) => receipt,
            _ => {
                sink.fault("essential native notification not admitted");
                let status =
                    std::fs::read_to_string(fixture.directory.join(format!("raised-{serial}")))
                        .ok();
                let failed = fixture.directory.join("failed").exists();
                let consumed = fixture
                    .directory
                    .join(format!("consumed-{serial}"))
                    .exists();
                let (pending, delivered) = slot
                    .lock()
                    .map(|state| (state.pending.is_some(), state.delivered.is_some()))
                    .map_err(fail)?;
                return Err(format!("native notification admission absent: action={serial} consumed={consumed} raised={status:?} source_failed={failed} pending={pending} delivered={delivered}"));
            }
        };
        let delivered = slot
            .lock()
            .map_err(fail)?
            .delivered
            .take()
            .ok_or("original capture absent")?;
        delivered.origin.validate().map_err(fail)?;
        assert_eq!(
            receipt.metadata().map_err(fail)?,
            (delivered.metadata, None)
        );
        let observed = delivered.metadata;
        assert_eq!(observed.source_seq, sequence);
        assert!(observed.observed_at.nanos >= metadata.observed_at.nanos);
        assert!(observed.enqueued_at.nanos >= observed.observed_at.nanos);
        // Busy consumes the original receipt on this approved pin. Fail
        // closed rather than reacquiring it or silently losing output.
        let mut presentation = match receipt.bind(delivered.capture, None) {
            Ok(value) => value,
            Err(error) => {
                sink.fault("original notification bind rejected");
                return Err(fail(error));
            }
        };
        assert_eq!(presentation.identity().observation, Some(observed));
        assert_eq!(presentation.identity().correlated_observation, None);
        // The same admitted item remains charged while preparation is
        // retryable. A bounded retry may not renew either original lease.
        // A failed/expired essential observation faults the fixture.
        let mut attempts = 0usize;
        let tag = loop {
            attempts += 1;
            let result = match presentation.prepare(&port, &manager, route, 128) {
                Ok(job) => job.run(),
                Err(error) => Err(error),
            };
            match result {
                Ok(tag) => break tag,
                Err(ErrorCode::Busy) => {
                    if delivered.origin.validate().is_err()
                        || sink.live_lease(ProviderInstanceId::FIRST).is_none()
                    {
                        sink.fault("original notification preparation expired");
                        return Err(
                            "original essential notification retired during preparation".into()
                        );
                    }
                    // A fixed limit on retries is an acceptance bound,
                    // not an extension of the existing health deadline.
                    if attempts >= 8 || Instant::now() >= original_preparation_deadline {
                        sink.fault("essential notification preparation remained busy");
                        return Err(
                            "original essential notification preparation remained busy".into()
                        );
                    }
                    tokio::task::yield_now().await;
                }
                Err(error) => {
                    sink.fault("essential notification preparation rejected");
                    return Err(fail(error));
                }
            }
        };
        tags.push(tag);
        drop(presentation);
        let ready = port
            .take_dispatch()
            .map_err(fail)?
            .ok_or("dispatch absent")?;
        assert_eq!(ready.tag(), tag);
        let mut native = port.begin_native_call(&ready).map_err(fail)?;
        delivered.origin.validate().map_err(fail)?;
        manager
            .invoke_fenced_speech(&port, route, &mut native)
            .map_err(fail)?;
        assert_eq!(native.text(), TEXT);
        let mut progress = native
            .retain_progress(NativeProgress::Started)
            .map_err(fail)?;
        assert_eq!(
            progress.acknowledge(&port),
            Ok(CallbackDisposition::Current)
        );
        let mut terminal = native.release(NativeTerminal::Completed);
        assert_eq!(
            terminal.acknowledge(&port),
            Ok(CallbackDisposition::Current)
        );
        assert_eq!(
            sink.ingress_bytes().ok_or("ingress accounting")?.0,
            initial_ingress
        );
        sequence = sequence.checked_next().ok_or("sequence exhausted")?;
    }
    assert!(tags.windows(2).all(|pair| matches!(pair, [a,b] if a != b)));
    assert_eq!(&*calls.lock().map_err(fail)?, &[TEXT, TEXT]);
    let accounting = port.accounting().map_err(fail)?;
    assert_eq!(
        (
            accounting.committed,
            accounting.completed,
            accounting.charged_bytes
        ),
        (2, 2, 0)
    );
    registration.close()?;
    assert!(registration.lifetime.ticket().is_err());
    assert!(!fixture.directory.join("failed").exists());
    drop(registration);
    drop(reducer);
    assert!(sink.is_closed());
    fixture.close()
}
