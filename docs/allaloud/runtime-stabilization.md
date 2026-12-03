# Runtime stabilization checkpoint — 2026-12-03

Branch: openspec/stabilize-windows-baseline; base 441906e1. This is a partial
implementation, not native acceptance or a production-safety certification.
The inherited corpus, parity expectations and platform trait signatures are
unchanged. No macOS implementation changes or Windows lab workflow edits.

## Findings and controls

| Finding | Source and intervention | Evidence / outstanding work |
|---|---|---|
| F04 | runtime events.rs, host.rs: live ingress 256, speech marks 64, exit one slot, page-build budget four including pending results | Portable saturation and generation tests; on overload fail closed for reader state and fail open for new keys, rather than silently dropping essential events. No native soak or capacity calibration. |
| F04 speech | runtime speech/thread.rs: 512 requests, bounded startup wait, bounded batch draining, worker health | Portable tests; queued speech and native provider interruption still need investigation. |
| F05 | runtime host.rs, Windows events/windows.rs and event_capture.rs: listener before hook, registration handshake, periodic health checks, fault exit | Source and portable tests. WinEvent readiness requires foreground and focus coverage; optional UIA registrations still logged separately. Native fault injection pending. |
| F12 | Windows hook/windows.rs: startup timeout, message queue before readiness, failed reinstall/pump ends worker, bounded join, nonblocking cleanup, panic guard at callback | Native compilation and hook safety tests pending. Reader chords retain old transient-contention policy. |
| F12 | okur/src/run.rs: system stop on startup error, runtime fault produces nonzero exit | Existing external control pipe is retained, not proven independent of every runtime stall. Need external watchdog/escape and multiple-instance native qualification. |
| F13 | Linux events.rs and keyboard.rs: liveness reflects thread completion | Native Linux hook shutdown and provider stalls remain unqualified. |
| F04 stale | runtime host.rs rejects older document-build generations, Windows events/windows.rs checks foreground after capture | Does not provide complete source-side window/focus epochs; same-window navigation and queued focus races remain. |
| F11/F16 | Existing diagnostics may contain user content; native COM, UIA/IA2 and hook boundaries remain | Synthetic fixtures only for shared logs. Secure-field redaction and dependency advisories not completed. |

## Queue and lifecycle inventory

The changed host ingress and speech requests deliberately fault on capacity
exhaustion; this avoids silently deleting a focus, command response or speech
request. Shutdown is separately signalled. Overflow is a stop policy, not
normal event coalescing or automatic recovery. Capacities are provisional item
counts, not byte or native-memory limits. Standalone EventSink::new consumers
retain their compatibility unbounded channel.

Further source-confirmed boundaries requiring policy review: runtime
settings_file.rs (settings writes), ui_host.rs (IPC), logging.rs and host.rs
(console output); Windows actions.rs (normal and bulk action requests),
events/windows.rs (page requests), event_capture.rs (UIA focus/selection/live
regions/window-opened/notification/deferred collections), OneCore command
queue; Linux actions and page/field workers; core retire.rs. Distinguish
one-shot completion channels from sustained producers. Existing Windows
refresh settling coalesces some requests, but cannot establish a bound on
the waiting queue when a provider is stuck. Blocking COM and AT-SPI calls,
provider memory, nested native queues, and full keyboard callback latency
are not bounded by this patch. Linux joins may block. No new thread is
assumed safely cancellable merely because its Rust handle was dropped.

## Focused FFI review

Windows hook/windows.rs: low-level callback pointer is checked for null and
negative hook code before interpreting the native structure; Rust panics
are caught at the outer callback boundary, with pass-through and a quit
request. Pointer validity/lifetime still depends on Windows' callback
contract. Message loop checks error separately from normal quit; readiness
now follows message-queue creation. A timeout/failed post or unresponsive
native callback is not proof the hook actually uninstalled. Native COM
initialization/uninitialization balance, MtaElement Send assumptions,
provider object lifetimes, callback reentrancy and process/desktop security
require a broader review. No new unsafe trait implementation introduced.
No exhaustive unsafe audit or security assurance is claimed.

## Measurements and reproducibility

Linux aiserver, Rust 1.99, cargo test dev profile; 10,000 small synthetic
Focus events, receiver deliberately paused, timing around each enqueue
attempt. This compares the legacy unbounded compatibility path with the
bounded live policy in the same executable; it is not an end-to-end
benchmark or comparable delivered throughput.

| Metric | Legacy | Bounded |
|---|---:|---:|
| Enqueue attempts | 10000 | 10000 |
| Accepted / final queue depth | 10000 | 256 |
| Rejected after capacity (including first fault) | 0 | 9744 |
| Enqueue attempt p50 ns | 1134 | 702 |
| Enqueue attempt p95 ns | 5763 | 805 |
| Enqueue attempt p99 ns | 10756 | 2896 |

Most bounded timings are rejected attempts, so do not infer speedup.
The measured result is a queue-depth bound under a paused consumer, not
memory usage, successful processing throughput or audio performance.

Run: cargo test -p okur-runtime --lib --locked -- --nocapture
Observed 47 passed, 0 failed, 0 ignored, 0.19 s test execution.
Strict runtime clippy with -D warnings -D clippy::indexing_slicing
-D clippy::string_slice passed; OpenSpec strict validation passed.
Native Windows x64/ARM64, whole-workspace clippy, parity and live tests
require GitHub CI on the branch. Do not infer them from Linux runtime tests.

## Lab and macOS handoff

Proposed common measurement format (not yet agreed with other agents):
record commit, architecture, OS, application/fixture, synthesizer/voice,
cold/warm mode, event/command correlation ID, monotonic timestamp in us,
stage (capture/enqueue/dequeue/engine/announcement/audio onset/recovery),
queue depth/high-water, accepted/coalesced/rejected counts, CPU/RSS and
sample count. Report p50/p95/p99 and misses separately; include 1000
navigation transitions and a 30-minute synthetic soak, slow providers,
large documents, rapid input, speech stop, hook failure, crash, shutdown,
application switching and two-instance tests. Measure audio onset separately
from speech-log publication. No sensitive content in artifacts.

No platform trait signature has changed. New public RuntimeError and
ExitReason variants require consumers to consider exhaustive matches.
Coordinate any future source-side generation/cancellation contract with
macOS agent before changing it. Lab owns native harness/workflows; use
existing workflows on this branch pending integration with its changes.
Direct cross-agent agreement has not been obtained.

## Acceptance still open

All OpenSpec tasks remain open: partial source audit and regression tests
do not complete the investigation. Outstanding code work includes native
queues/coalescing, worker heartbeat and stalled providers, independent
emergency exit, robust key-up/modifier recovery, complete stale-result
rejection, speech fallback under ongoing failure, and diagnostic privacy.
External blockers: native CI outcomes and manual Office/Explorer/browser,
coexistence, secure desktop, recovery and multi-instance tests; real
audio and RSS/CPU measurements. Retain a working alternate reader; do
not distribute this checkpoint as a safe daily-driver release.


## Second implementation batch (38347386 and follow-up)

The first checkpoint 3e4f8ba2 passed full workspace CI (46988585388) and
OpenSpec CI (46988596869). Native workflow 46988591059 passed x64 live
accessibility, native builds, ARM64 unit testing, recorded parity and speech
checks; ARM64 live acceptance timed out waiting for the WinForms fixture
window before interaction with the reader. This is an unresolved lab blocker,
not evidence that ARM64 reader interaction passed.

Source changes and regression coverage:
- Windows instance.rs/control.rs/windows.rs/process.rs: desktop-scoped,
  session-local named stop event, signal-only client access, dedicated wait
  thread, latched keyboard pass-through, normal shutdown request followed by
  self-termination after 12 seconds if the process is still alive. No new
  global interception chord. Legacy pipe compatibility remains. The new
  reader refuses startup when its independent stop event cannot be made.
  Emergency-stop unit tests include a deliberately stalled subprocess.
  Hard termination can lose unsaved settings, speech or diagnostics; it
  must not be confused with successful graceful shutdown.
- hook/windows.rs: left/right modifier tracking, release pairing after
  pass-through, nonblocking callback lock and emergency latch. Native lost
  key-up, desktop transitions, concurrent-reader and crash safety remain
  acceptance cases.
- events/windows.rs: one pending page capture, coalescing by strength within
  an epoch; foreground and new-document invalidation, before/after capture
  checks, explicit worker handle and bounded shutdown. Tests cover 10,000
  refresh submissions, stale epochs, close and priority.
- actions.rs: bounded ordinary (128) and bulk (32) queues; overload or
  disconnect faults live runtime instead of accumulating work.
- event_capture.rs: live UIA queues capped at 128, critical overflow faults
  rather than silently evicts, wake messages coalesced, bounded pump batches
  and WinEvent reentrancy checked; UIA callbacks contain panics. Recording
  compatibility retains its separate prior policy.
- com.rs: checked, thread-affine MTA guard balances successful initialization
  on the changed native workers. Existing other COM sites and native
  interface ownership still require review.
- runtime speech/thread.rs: native speaking-status calls on speech worker,
  cached engine-side state, 15-second native operation deadline. Fault test
  observes an expired operation while provider lock is held.
- runtime events.rs/host.rs: monotonic enqueue-to-dequeue wait and depth
  diagnostics, deliberate low-priority mouse shedding with critical reserve,
  and explicit worker fault notification. Tests for mouse storm, startup
  critical flood, listener death and hook initialization failure.
- runtime settings_file.rs: one pending snapshot per known file/category,
  one wake slot, generation flush barrier; never waits for queue space.
  Flush completion is not proof all filesystem writes succeeded. Spawn
  failure retains old synchronous fallback, later disconnection is logged.
  Tests cover 20,000 submissions while the writer is paused and normal
  latest-settings persistence.
- runtime ui_host.rs: helper request queue 128; fault on saturation or
  disconnect, bounded close submission/wait. Test covers stalled helper.
- core retire.rs: queue 16, refused buffer freed on caller. Bounded item
  count trades memory growth for possible caller latency under overload.
- runtime logging.rs/host.rs: bounded diagnostic and console queues, raw
  typed key/text removed from host logs; malformed helper messages omit
  contents. Other diagnostic paths and speech logs may contain private
  data, and PRIVACY.md now explicitly states that. No secure-field safety
  certification.

Verification: 55 portable runtime tests passed, strict core and runtime
Clippy passed, formatting and strict OpenSpec validation passed. GitHub
Dependabot API returned zero open alerts at time of query; this is not a
complete RustSec or transitive advisory scan. cargo-audit/cargo-deny are
not installed locally. Native validation for 38347386 was dispatched as
46992283559 and 46992288947; follow-up changes require fresh CI.

Lab handoff: reviewed lab branch 10fb6872, its measurement schema and
historical x64 results (30/30 navigation, p50 81 ms, p95 122 ms, p99
132 ms, sampled peak RSS 27.2 MiB, startup 338 ms). These are the lab's
historical baseline, not a post-stabilization measurement. ARM64 startup
196 ms but no usable navigation latency because foreground setup failed.
Keep the lab's speech-log epoch timestamps and readiness markers; the
new runtime queue_wait_us and depth diagnostics measure only ingress
waiting. Use synthetic data, preserve both artifact formats. Full
correlation IDs and audio onset comparison are still absent. No lab or
macOS agent coordination claim beyond reviewing the lab's branch.

Remaining acceptance: complete source-to-engine focus/document and action
generation guarantees (including same-window and check/send races);
heartbeat or independent supervision for every stalled native worker;
recoverable sustained provider failures without waiting for overflow;
Linux and OneCore nested queues, native provider cancellation/ownership,
complete secure-field and diagnostic privacy checks, byte-level memory
budget and real latency/CPU/RSS/soak results. Native Windows manual
Office/Explorer/browser, JAWS/NVDA coexistence, desktop/session switches,
multiple instances, lost modifier releases and emergency recovery are not
yet signed off. Use a known-good alternative reader for experiments.
Do not archive the OpenSpec change or merge to main before acceptance.

## Third implementation batch

Previous checkpoint 9f3f0d18: OpenSpec CI 46993157464 passed. Workspace
CI 46993145784 failed on a prohibited unwrap in a new test; corrected here.
Native workflow 46993151328 passed x64 builds, unit and live tests;
ARM64 build/unit succeeded but the hosted live fixture failed to initialize.
These results refer to the previous revision, not this batch.

- Source document epochs now travel with live page events, are checked at
  ingress and dequeue and after taking the engine lock, and remain attached
  to async rebuild/parts results. Essential unscoped focus events preserve
  FIFO ordering. Ordinary post-edit Windows text reads carry foreground,
  keyboard-focus HWND and epoch; mismatch discards superseded reads before
  and after provider work, with an additional epoch check at consumption.
  Same-HWND focus identity, an epoch change during installation, and
  target binding for side-effecting actions are still incomplete.
- An independent OS-thread watchdog checks busy periods every 100 ms:
  keyboard handling 750 ms, engine event processing 15 s, Windows event
  pump 20 s, page capture 30 s, ordinary/bulk actions 15/60 s. Faults
  disable interception without the engine lock and request orderly exit.
  Thresholds are provisional. Stalled OS/COM calls are not forcibly
  cancelled; callbacks already inside a provider and Linux native work
  are not exhaustively supervised. External emergency stop remains
  necessary for a reader that cannot complete shutdown.
- Speech recovery tries the current provider once, then the alternate
  (Windows OneCore/SAPI5), and faults after unrecoverable failure.
  Successful stop calls no longer erase failed-speech counts. Batch
  size capped at 512, OneCore queue capped at 512, silent history capped
  at 512 entries of at most 32 KiB each. No forced silent recovery for
  a non-silent provider. Native nested-worker liveness and real audible
  interruption/recovery still need acceptance.
- Secure input defense: suppress echo/edit text retention for explicitly
  protected focus or protected page field; sanitize protected focus
  values and text, ignore protected value changes. Windows UIA/Win32
  password checks prevent focused text requests, IA2 explicitly protected
  fields omit value/text reads, and UIA cached protected values are omitted
  from captured nodes. Synthetic core regression passed. Unknown or
  incorrect provider metadata, delayed focus, other diagnostics, and
  live native password fixtures still require validation.
- Lab handoff 5d1ab2c2 (establish-windows-validation-lab): addressed
  slider value-change suppression within the focus-echo interval by
  exempting the slider control type, preserving selection/list dedup.
  Native proof remains pending. WinForms TreeView child identity and
  stale window title before focus synchronization remain open. Do not
  weaken the lab assertions. The lab reports independent paced focus
  p50/p95/p99 51/76/88 ms x64 (30/30), 52/93/125 ms ARM64 (22/30),
  and 200/200 ordered fixture focus events on each architecture.
  These are lab measurements, not a controlled before/after result
  for this branch or proof of audible speech timing.

Local evidence: 60 runtime tests passed before the last privacy and
stop-count edits; targeted core secure-input test passed after them.
Strict core/runtime clippy passed before final native-only edits.
Formatting, strict OpenSpec validation, diff checks, added-line
prohibited-pattern scan, and the UIA layering ratchet (250) passed.
Full final revision tests and native CI are separate acceptance gates.
Reference corpus and expected replay outputs unchanged. Do not archive
or merge; the remaining native and manual acceptance gates still apply.


## Fourth implementation batch

The 4494cf48 checkpoint built on both native architectures. CI 46996445319
failed the existing localization audit in the core on Windows/Linux/macOS;
the private AOM attribute key was missing from the literal allowlist.
Native run 46996449989 passed the x64 unit and live suite; ARM64 unit tests
failed the same audit and the hosted live fixture did not become visible.
OpenSpec 46996454407 passed. No changes to the catalog's enforcement.

- Slider: retain real value-change events despite a recent focus; announce
  the changed value alone (including localized percent), not its label.
  The lab independently implemented the announcement in b3df0dc3.
- WinForms native tree: a named, focused MSAA outline child in OBJID_CLIENT
  can correct a UIA tree-container focus; resolve the single selected UIA
  item only when its name and ancestry corroborate that evidence. If no
  child can be resolved, announce confirmed MSAA facts only; never treat
  an MSAA child ID as an index. Preserve focused child selections through
  ingress and conversion. Lab commit 91f72af6 independently implements the
  container fallback; reconcile in an isolated integration branch.
- Insert+T reads the new foreground window's system caption when it differs
  from the last delivered window identity. Use the page/native window key,
  not the previous native control. Same-window semantic titles and viewer
  behavior remain unchanged. Skip same-process window-text calls on the
  hook path and desktop/menu captions. Foreground changes during the query
  invalidate it.
- Queued reader chords retain foreground HWND; reject if it differs at
  delivery. Use one marked SendInput batch and do not retry partial
  injection. This is not an atomic Windows target guarantee; a focus
  switch between validation and SendInput is still possible. Explicit
  target binding for page/UIA actions remains outstanding.
- Scope change notifications to the observed foreground HWND and stop on
  failed message-pump wait or unexpected WM_QUIT. MSAA protected fields
  omit actual values/text; the model honors protected edit flags and does
  not restore text from the recorded context. Remove raw keyboard labels
  from generic key timings and content from edit-echo diagnostics. This
  is defense in depth; the opt-in speech/trace logs are still sensitive,
  and native/provider transition privacy needs acceptance.

Local portable checkpoint before final native/privacy/title refinements:
746 core + 60 runtime + 83 Windows-model + 7 localization tests passed
(896 total, three ignored), strict Clippy passed for all three libraries.
Subsequent refinements require fresh CI. Formatting, strict OpenSpec and
catalog checks pass. Reference data and expected replay output remain
unchanged. Keep the OpenSpec acceptance tasks open.


### Combined lab validation branch

Integration branch `integration/windows-stabilization-348ceeb6-lab-02cce5f8`
combines stabilization 348ceeb6 with laboratory 02cce5f8. The only
implementation conflicts were native slider speech and the WinForms
TreeView fallback. Retained localized percent speech and the stricter
focused-child/OBJID_CLIENT checks plus both agents' regression tests.
The expanded lab fixtures and assertions are retained unchanged. No
merge into main or either agent's source branch.
## Fifth batch: parity correction and fault propagation

Integrated stabilization 348ceeb6 with lab 02cce5f8 on independent
integration/windows-stabilization-348ceeb6-lab-02cce5f8 (8f619a58);
no changes to main or the lab's own branch. Both native builds, packages,
speech synthesis, recovery, Electron and TreeView child tests passed in
47000895965. Slider value speech still fails on both architectures despite
independent fixture value delivery. Tauri activation speech and several
ARM64 application, browser and storm checks also fail. The typing-echo
assertion reads raw character content from debug output; the privacy
change intentionally replaced it with a content-free character count.
The lab needs a privacy-compatible synthetic echo observation, not a
restoration of raw key logging. No assertion has been removed or weakened.

Hermetic CI 47001245553 passed Windows gate and Clippy but failed three
corpus parity assertions on all platforms, covering steps s12-s20 of
280-web-forms-arrows-auto-forms. Root cause: removing password TextContext
also removed the caret context on which Auto Forms Mode relies. New
protected-page regression verifies vertical exit without text reads,
retention, echo or caret movement. Native password state is now considered
only in native mode. Expected corpus and reference artifacts unchanged.
Full replay must pass again before acceptance.

Runtime now faults rather than continuing after a live engine/provider
panic; on_overflow notification precedes fault logging. Off-engine page
builds check document scope before beginning and publishing, are monitored
by the busy-worker watchdog, and fault on unexpected full result queues.
This is logical cancellation, not interruption of arbitrary blocking
native work. Added regressions for fault propagation, rejection of stale
builds, and full result queues. Full native and portable acceptance remains
open. A pre-fix local compile caught a missing Duration qualification and
the correction is included. Do not archive the OpenSpec change yet.

## Sixth batch: foreground recovery, embedded Chromium and speech health

CI 47002591287 at 2f290420 passed all platform-neutral tests, full corpus
replay, Windows workspace gate, Clippy and tests; OpenSpec 47002595307
also passed. The local compile/test job timed out (Clippy completed).
No corpus or expected results changed.

Analysis of downloaded run 47000895965 synthetic artifacts:
- Both sliders really announced 10 and 20 (after independent native
  values 1 and 2), so the event-to-speech path is working. The WinForms
  TrackBar uses a default 0..10 range while the provider supplies a
  normalized value; the existing speech contract prefers a provider's
  reported value. This explains the mismatch; a separate direct range
  pattern probe would establish the precise provider representation.
- Tauri's DOM activation and title mutation succeeded. Its live-region
  event named a render HWND and negative object ID, but IA2 capture
  searched only direct render children of the top-level host, failed,
  and fell back to UIA for the page. The missing announcement remains
  a native acceptance failure, not an activation failure.
- ARM64 Edge navigation keys were passed to the application while the
  engine remained in desktop shell mode. The later real foreground
  transition loaded the page and subsequent navigation worked.
  ARM64 Notepad also had missing focus before native reading.
  Hosted-window interference is possible; do not classify these as
  exclusively harness failures.

020dd9f3 adds a bounded visible descendant lookup for nested WebView2
render windows (direct child fast path retained), direct event render
object resolution with unique-ID confirmation before subtree reads,
foreground-root validation before/after live-region capture, and bounded
foreground-focus recovery after 250, 750 and 1750 ms if normal events
have not established a usable focus. Normal confirmed focus cancels
the retries. Unit tests cover retry exhaustion and cancellation. A
provider call already running cannot be forcibly interrupted. Multiple
simultaneously visible embedded render windows remain a document
selection limitation; a live region is bound to its exact render HWND.
Native live results are not yet established for these changes.

Combined integration branch
integration/windows-stabilization-020dd9f3-lab-02cce5f8 (0bd7b777):
preserves the lab branch and prior merge resolutions; only the combined
branch sets the slider fixture to explicit 0..100 range and 10-unit
increments, verifies exact 10/20 speech and independent raw values,
uses content-free single-character echo diagnostics plus exact native
text mutation, and requires browser buffer readiness before ordinary
navigation. The echo check no longer proves the actual echoed letter;
it measures dispatch and delivery separately, not audible output.
Native run 47004629774 started; no passing claim yet.

8b5068cf adds a nested OneCore worker exit latch, a 30-second busy/progress
deadline checked without native provider calls, cancellation on worker
loss or queue exhaustion, a hard 320-Unicode-character synthesis chunk
limit, and 32 MiB WAV read limit. The shared speech worker polls nested
health even during idle (250 ms), attempts existing bounded primary
and alternate-provider recovery, and faults the runtime if recovery
fails. A successful async enqueue is insufficient to reset the recovery
budget until the worker confirms nonempty playback submission. This is
not proof of audible output. Unit tests cover dead nested providers,
stale native work, worker exit and unbroken Unicode tokens. Native and
portable CI 47004982150 started. Recovered providers cannot guarantee
replaying the interrupted utterance; stuck native calls are not forcibly
terminated in-process. Keep the independent emergency exit available.

Remaining gates: full native lab including Tauri, browser and storm;
real password and input-transition privacy tests; actual speech fallback
and audio-onset measurements; controlled load/soak and advisory audit;
target-scoped side effects, manual JAWS coexistence and Office. Main and
reference evidence unchanged; no archive or release claim.

## Seventh batch: first fully green native laboratory, core scope and assurance

The combined integration checkpoint 0bd7b777 passed **38/38 jobs** in native
run 47004629774, including x64 and ARM64 compilation, workspace tests, replay,
portable packages, speech synthesis, desktop reader/controls/applications/
recovery, Chrome and Edge modes and landmarks, Electron, Tauri, and
performance laboratory. The Tauri embedded render fix and foreground
recovery were included; later OneCore supervision was not. This validates
that exact combined checkpoint, not the latest stabilization tip.

Native performance artifacts from that run (30/30 paced alternating
native button focus transitions on each architecture; no repair-interrupted
samples or duplicate matching speech-log entries):

| Metric | x64 | ARM64 |
|---|---:|---:|
| Fixture focus callback to matching speech log p50 / p95 / p99, ms | 46 / 59 / 63 | 54 / 58 / 81 |
| Harness invocation to matching speech log p50 / p95 / p99, ms | 65 / 83 / 83 | 71 / 78 / 102 |
| Peak sampled working set, bytes | 28798976 | 38518784 |
| Average sampled CPU, percent of one core | 9.22 | 11.40 |
| Launch to hook observed, ms | 652 | 3623 |

These timings are not audible onset, a controlled before/after speedup,
continuous CPU utilization, or complete process RSS profiles. Startup
on the hosted ARM64 runner remains variable. Storm and large-document
suites passed separately.

63ee845f records first successful WASAPI buffer submission and advances
the busy deadline only when native playback makes progress; a long valid
utterance does not itself imply a stalled device. 89c6b2b2 synchronizes
source epochs at the live core boundary and invalidates already deferred
page refreshes and rebuild generations when the source changes. It
retains the held buffer for ordinary focus return. It does not make
arbitrary native provider calls interruptible or fully bind every action
to a document. Added a regression covering queued refresh and stale
rebuild rejection. Fixed native test-module ordering after strict
Clippy caught it; no lint exemptions.

RustSec cargo-audit v0.23.0, release archive SHA-256
b77993532b253fcbf550996d7716465ec3d734d4e74e7f87bfb65a19add0fb59,
database commit 95ffa3a6ea9f8b8b614bc6c85eff2937f9cc758b, 279 locked
dependencies scanned. Initial report: 0 vulnerability entries, two
soundness warnings and three unmaintained warnings. Updated only
rustix 1.1.5 -> 1.1.6 (RUSTSEC-2026-0486) and tokio 1.53.2 -> 1.53.3
(RUSTSEC-2026-0386). Repeat report: zero vulnerabilities and no
remaining soundness warning; three unmaintained Linux D-Bus transitive
dependencies (zvariant, zvariant_derive, zbus_names; RUSTSEC-2026-0370,
0372, 0371) remain. No patched versions listed for those warnings.
Linux adapter work must track replacement/upstream resolution; no
advisory suppressions. The CI advisory gate denies unsound warnings and
vulnerability findings, reports maintenance warnings, and checks the
audit binary digest before execution.

90f01f26 adds a deterministic 1,000-round mixed ingress test: each
round attempts 320 mouse events, preserves sixteen exact ordered focus
events, rejects an old scoped page and delivers the current page. Fixed
histogram reports upper-bound p50/p95/p99 queue-wait latency, no
per-event accumulation. A separately invoked 30-minute test repeats
the same load at 20 ms pacing; CI captures elapsed time and process
peak RSS via time -v. This is synthetic ingress, not full application
or audible performance. d54f7c4b puts assurance in the registered CI
workflow (a standalone workflow on a non-default branch cannot be
dispatched yet); CI 47006528845 launched with soak=true. Results pending.

Remaining acceptance: repeat native build and live lab on latest combined
source including nested speech health, core epoch checks and updated
lockfile; manual Windows/Office and JAWS coexistence, real protected-field
transition privacy, deliberate speech provider loss, extended stress,
and tighter target identity for queued native side effects. Do not
archive the change or merge main merely on the earlier green run.

## Eighth batch: source-bound actions and native array validation

CI 47006528845 (d54f7c4b, same code as 34e7cc23) completed the Windows
source gate, strict Clippy and workspace tests, Linux and macOS portable
tests and workspace checks, format/reference integrity, and RustSec
advisory gate successfully. Its 30-minute synthetic soak is still
running. Do not dispatch another CI on that branch until it finishes:
the workflow's concurrency policy cancels older runs on the same ref.

The later combined native run 47006712507 (c9985804) completed 36/38 jobs
successfully, including native compilation/tests, parity, packaging,
both Tauri and Electron, Chrome/Edge, controls, applications, reader,
recovery and speech. ARM64 performance and consolidated acceptance
failed. This does not invalidate the earlier exact 38/38 checkpoint.
The ARM64 performance artifact has zero paced samples: the initial Tab
was independently delivered to Beta action, but a WSL/Windows Terminal
window took foreground at about the same time. The reader announced
that actual foreground, not the expected button. Keep this failure
visible; neither a successful paced workload nor a reader regression
is proven. ARM64 storm delivered all 200 ordered focus transitions and
large-document start/end both passed 10/10. x64 paced focus passed 30/30,
zero observed duplicate matching entries, focus-to-speech-log p50/p95/p99
41/49/49 ms, invocation-to-log 55/64/69 ms, sampled peak working set
28,893,184 bytes, average sampled CPU 10.01% of one core. These are
speech-log observations, not audible onset or controlled speedups.

e5236e5d addresses a specific queued-action hazard: the old
page_in_front() could wait until *any* Chromium window was in front,
then resolve a previously captured object's ID there. Accepted live
buffers now bind their source epoch to the native window recorded
by PageRequests. Queue entries retain the exact HWND, process ID and
epoch for IA2/UIA focus, activation, object mouse routing and highlight
scrolls. Recheck the identity after provider lookup and immediately
before an effect; reject mismatched IA2 unique IDs or UIA RuntimeIds.
Only an actual registered UI helper PID may briefly occupy foreground
during the reader's dialog dismissal; the original target must return
within the 500 ms budget. That exception permits the expected epoch
transition, then fixes the operation's observed epoch for delivery.
No arbitrary new foreground page is eligible. Native text caret and
mouse-to-character work also checks the queued HWND/focus/epoch, and
rejects protected Win32 edits. IA2 caret-boundary reads refuse protected
objects before requesting text.

This is a reduction in stale-target risk, not atomic Windows action
binding: an app can change between final validation and native call;
same-window tab transitions during dialog dismissal still rely on
verified object identity. A legitimate action may be rejected if the
dialog's focus/epoch changes before it is enqueued. Office actions,
global pointer clicks/drags, same-HWND UIA control changes and arbitrary
provider cancellation still require separate review. Do not claim full
input-target or protected-field acceptance from this implementation.

The FFI audit found that runtime_id and text_range_rectangles claimed to
validate SAFEARRAY rank and element type but instead directly copied
from provider pointers using the first dimension's count. Added owned
array/access-lock guards, dimension, element size, scalar vartype,
bounds, null/alignment checks, and limits (256 runtime ID components,
40,000 rectangle components). Reject incomplete quadruples and invalid
coordinates. Added native OleAut array tests (null, wrong type, empty,
oversized, valid) and pure PageTarget identity tests. No unsafe provider
pointer is accepted as a valid arbitrary memory address: the COM
contract still must supply a valid allocated descriptor.

Formatting and strict OpenSpec validation pass at e5236e5d. Fresh
native validation and strict CI are needed; no archive, release claim
or merge to main. No reference data changed.

## Ninth batch: completed soak and correlated edit reads

CI 47006528845 at d54f7c4b completed all six jobs successfully.
The controlled synthetic ingress test ran 1,800.0076 s, 84,716 rounds;
1,355,456 critical focus events preserved in exact order, 18,976,384
mouse moves delivered and 8,132,736 deliberately shed. Each round also
rejects a stale page event and delivers the current one. Peak depth
242/256, zero faults, histogram upper p50/p95/p99 127/127/127 us.
Time -v reports maximum resident set 52,956 KiB for the test command.
This is synthetic ingress, not native desktop/audio endurance or a
continuously sampled reader memory profile.

CI 47008464615 at combined 59ca46ec passed seven jobs; the optional
soak was skipped because the earlier run covered it. Native run
47008468646 passed 36/38: both performance suites and all other native
suites passed except x64 Advanced controls and aggregate acceptance.
The failure is real: a delayed Home read at caret 0 was handled after
the next Right key's pending command was set, announcing X, and the
correct subsequent caret-1 read had no pending command to announce q.
Word and selection tests were consequently not reached in that group.
Latest performance artifacts (30/30 each, zero observed duplicates):
x64 fixture focus to speech log p50/p95/p99 27/40/45 ms, ARM64
58/73/83 ms; sampled peak working sets 28,893,184 and 38,223,872 bytes.
These are not audible latencies or controlled before/after speedups.

acd95212 introduces request identities for Windows live edit reads.
Only the latest matching completion can finish its pending command.
Older completions and unsolicited text during a pending tagged read
cannot consume the newer key. Focus and source-epoch changes cancel
outstanding tokens. Untagged replay semantics stay unchanged.
Regression tests model delayed Home versus Right and focus transitions.
Latest-key-wins coalescing remains intentional; this does not promise
a separate snapshot or utterance for each rapid key. Additional native
protected-input checks and live page protection state reduce exposure
during delayed focus transitions; same-HWND web transitions and actual
audio remain to be tested. CI 47058391269 started. The proposed additional
synthetic privacy fixture could not be installed through the execution
interface; no new live privacy test result is claimed.

## Tenth batch: voice-path robustness and startup diagnostics

CI 47058391269 passed strict cross-platform checks and advisories.
Native 47058776358 at 6c872ec5 passed 35/38; both Advanced controls
suites passed, including the earlier Home/Right failure. Remaining
failures: ARM64 Electron reader startup timed out during event
registration (keyboard hook was never installed); ARM64 Desktop
initial Tab independently reached Beta action but foreground changed
to a WSL/Windows Terminal window before the reader's delayed capture.
Consolidated acceptance failed as required. Do not relax those checks.
Native registration lacked stage telemetry: c664da6e adds live stage
and elapsed-time logs without changing the deadline or readiness gate.

c664da6e additionally validates OneCore WAV PCM format tag, channel
count, sample rate, byte rate, frame alignment, bit depth, bounded
chunk arithmetic and complete frames, with malformed-input regression
tests. It replaces the blocking DataReader LoadAsync join with
cancellable polling and bounds the reported loaded length. Native COM
calls themselves are not guaranteed preemptible. CI 47060913306
dispatched; native audio/driver acceptance remains pending.
See voice-roadmap.md for current interchangeable speech backends,
existing CLI voice selection and separate higher-quality voice options.

## Eleventh batch: same-window final focus recovery

Native 47061114253 (2c8a0556) passed 36/38, including speech,
both advanced-control suites and paced performance. ARM64 Storm
delivered all 200 independent fixture transitions in exact order,
but the speech log retained Beta when the fixture ended on Alpha.
The event capture then logged an unusable final focus chain and
subsequent deduplicated reads. The explicit Insert+Tab also spoke
Beta, so this is a reader recovery defect, not a relaxed timing gate.
91d8f94c extends the existing bounded recovery budget to a foreground
and keyboard-focus HWND pair, rearms on incomplete final captures,
and clears the stale dedup entry. It adds regression coverage for
same-window transitions, return to an already confirmed HWND,
and bounded exhaustion. New strict/native verification is required.

The natural-voices branch is being qualified separately, then merged
with this change into a disposable combined integration branch.
Native 47063646531 at eefe628a confirmed selected SAPI PCM rendering
on x64 and ARM64 with Microsoft David. Both emitted 176856 PCM bytes
(24 kHz mono) and identical SHA256, and rejected unknown IDs.
Render elapsed time 86 ms x64 / 108 ms ARM64 (not audible latency).
No Narrator natural voices were installed on these runners.

## Twelfth batch: bounded mouse input and shutdown

Combined native CI 47063646531 at eefe628a passed all 38 jobs.
Combined strict CI 47064946338 at 1dddd01d passed all seven applicable
jobs, including Windows lint/tests; optional synthetic soak skipped.
The later native 47064941803 failed ARM64 Electron activation and
Storm input at guarded keyboard injection, before dependent checks.
Electron foreground journal identifies the Microsoft account popup
and SearchHost; Storm identifies hosted-compute-agent console.
Keep these failures visible; they do not establish the new recovery
change passes the exact stress workload.

96608263 / 9623ba1a replace per-click detached threads and bulk drags
with one bounded 32-request mouse lane. Ordinary clicks are bound
to foreground identity; own-dialog dismissal preserves the existing
tray-click path. Each injected button transition is checked; only
synthetically owned buttons are released on failures and shutdown.
Drag interpolation uses widened arithmetic; release is attempted
even after cursor movement fails. Runtime explicitly drops actions
after removing its hook, with bounded mouse-worker join. This is
best-effort cleanup, not a guarantee after forced process termination,
a secure-desktop switch, or failed native SendInput. Manual mouse
lock/drag and coexistence testing remains required.

## Twelfth batch follow-up: native evidence
Strict stabilization 47066117741 at 9623ba1a passed all five
applicable jobs; combined strict 47066389153 at 778ee20b passed all
seven applicable jobs. Native 47066384355 at 778ee20b passed 35/38,
including both performance/storm suites and the newly added stock
voice rendering diagnostic. ARM64 ChromeLandmarks could not bring
the fixture foreground (repeated SearchHost takeover); ARM64 Edge
failed the guarded Ctrl+Home injection at table navigation (runner
journal includes Microsoft account popup, SearchHost, WSL).
Neither failed check established an actual reader navigation result.
Retain both failures and aggregate failure; rerun failed jobs at
the same SHA, without relaxing foreground guards.

## Independent rerun and package verification

Native 47066384355 attempt 2: all 37 individual jobs successful,
aggregate incorrectly consumed old Edge artifact (duplicate names from
two attempts). Independently downloaded 30 latest diagnostic artifacts by
creation timestamp and explicit artifact ID, then ran unmodified coverage
report: 46 passed suites, 2 speech suites blocked solely on unavailable
render endpoints, 510 passed scenario checks, 4 blocked checks, 0 failed
or missing scenarios. Evidence retained in
/tmp/allaloud-beta-verified-778ee20b/{artifact-selection.json,report/coverage.json}.
Not represented as a green Actions aggregate.
Verified both packaged ZIP SHA256 digests, internal checksums, BUILD.json
compiled/resealed SHA 778ee20b7a1336e0af25ca848ffb65a6614094ff, and PE machine
for both executables. ARM64 ZIP 5072877 bytes SHA256
2811b99594e95ded913a93ca79511c11e95de4dd6a1a396bc1f6c722d280c54a;
x64 ZIP 5306728 bytes SHA256
7f4f16c3e0afb72564c6f19649835bc470192b06daa443b9f8540390c8fce226.
This is a qualified fallback checkpoint, not the latest voice candidate.
abf10ea3 integrates voice improvements and explicit overwrite for each
job-owned artifact; new strict and native runs 47068522967 / 47068517794.
Actual audio onset, natural voice playback, and manual acceptance remain
unverified. No proprietary models or adapter binaries included.
