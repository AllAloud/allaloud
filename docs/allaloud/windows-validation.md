# Windows validation and experimental packages

The independent AllAloud repository preserves the original Okur code and reference corpus.
The experimental Windows workflow builds on native x64 and ARM64 runners, checks PE
architecture, runs the console, packages portable test binaries and checks recorded parity.
The ARM64 job also runs the original workspace tests; x64 is covered by the existing CI.

Live checks exercise a synthetic WinForms application and local web page, using the upstream
keyboard harness and speech log. They require an interactive runner session. Failures or
missing capabilities are visible as failures, with diagnostics uploaded even on error.
The SAPI probe enumerates reader voices and renders synthetic audio via OS COM; it does
not claim to validate human-perceived audio output or the entire reader synthesis pipeline.

Packages are unsigned and have no UIAccess. They are not installers or production releases.
Use a fallback screen reader; no automatic start, elevated installation or secure desktop
access is provided. The original executable names stay in place pending baseline validation.
The experimental launch script isolates settings in LOCALAPPDATA/AllAloud.

## Independent lab — branch implementation (2026-12-03)
The last completed pre-change hosted run [46981334166](https://github.com/AllAloud/allaloud/actions/runs/46981334166)
at 31d9d7a7 passed all eight x64 live assertions including link navigation (U)
and shutdown. ARM64 reader initialized and installed its hook in session 2;
the fixture never became discoverable. Downloaded ARM64 fixture stdout/stderr
were empty; reader debug logged an initial Microsoft account privacy dialog,
then foreground/focus events. Causation is not established. Both builds,
parity, SAPI and ARM64 workspace tests passed. Historical evidence only.

The new workflow seals three native release executables using PE machine,
checkout SHA and SHA256; independent jobs verify these before use. Native
workspace tests compile their own test harness (not the release executable).
Failed downstream jobs can be rerun within the same Actions run, retaining
same-SHA artifacts for 14 days. No self-hosted runner. Browser jobs run Chrome
and Edge independently; shutdown is tested even if navigation fails. Desktop
fixture uses runner-native PowerShell 7 STA and logs process architecture,
initialization, window shown and lookup failure. This is a hypothesis to test,
not a claimed ARM64 fix. Per-suite JSON uses passed/failed/not-reached/blocked
states; blocked is not a pass. Debug, speech and command traces are synthetic
hosted-runner diagnostics. Do not use the public workflow with personal data.

### Coverage (historical versus newly scheduled)
| Capability | x64 prior | ARM64 prior | New check / remaining scope |
|---|---|---|---|
| Native build, PE, replay, SAPI | pass | pass | independent mandatory jobs |
| Basic desktop focus, title, dialog, edit | pass | not reached | native fixture, pending |
| Checkbox, radio, slider, multiline focus | untested | untested | new assertions, pending; state/navigation incomplete |
| Chrome headings/link | pass | not reached | pending rerun |
| Edge headings/link, both browsers table/list/form/button/landmark | untested | untested | new assertions, pending |
| Graceful stop | pass | not reached | independent finally, pending |
| Restart, crash, recovery | untested | untested | launcher restart coverage pending; crash recovery not implemented here |
| Timing, sampled memory and CPU | untested | untested | 30 paced alternating focus transitions; pending |
| Portable ZIP local/space/SMB UNC | build only | build only | new extraction, checksum, actual launcher acceptance; pending |
| Menus, text/selection/echo, grids/trees, Explorer/Notepad, Settings | untested | untested | next fixture/real app iteration |
| Browse/focus transitions, dynamic ARIA, notifications | untested | untested | next browser iteration |
| Speech interruption, sustained/large doc workloads, event loss | untested | untested | coordinate runtime instrumentation |
| Electron/Tauri | untested | untested | isolated fixture investigation pending |
| Licensed JAWS, Office, actual audio, braille, secure desktop | local only | local only | checklist below; no claims |

### Timing contract
Harness timestamp before each lab invocation versus matching speech JSONL
t_ms (epoch milliseconds). Includes process startup and injection; wall-clock
can move; negative or missing samples are invalid. This is NOT key-to-audio,
pure key-to-engine, or focus-event-to-speech latency. Nearest-rank p50/p95/p99
are reported with valid sample count, failed/not-reached counts, matching
entry duplicates observed in the bounded check window, sampled working set
and cumulative CPU seconds. These are not complete event-loss/duplication
counts nor continuous utilization. Startup is launch to observed hook-ready
debug marker, not auditory readiness. Runtime agent owns monotonic timestamp
and correlation IDs at key capture, native focus, event enqueue/dequeue,
speech dispatch and stop; coordinate a versioned optional trace interface
before tighter measurements. Do not use real accounts or PII for traces.

### Local validation checklist (Parallels, or authorized Windows machine)
Keep a known working screen reader available; use a synthetic document and
test account. Do not run public CI on a personal computer. Use a separate
folder and record OS build, architecture, app/reader versions, exact package
SHA, voice and keyboard profile. Stop immediately if ordinary access is
lost. Verify START/STOP from local, spaced and Parallels UNC shared folders;
start/quit twice, verify keyboard returns to normal and established reader
works. Test File Explorer create/open/rename a disposable file; Notepad
multiline editing, character/word/line and selection; Settings navigation
without changing sensitive preferences; Chrome/Edge headings, links, forms,
tables, focus/browse transitions and live regions; BlindBase game list and
board navigation; Office Word/Excel only with an existing license. Compare
JAWS/NVDA behavior in separate sessions, not concurrent hook tests. Test
voice change, interruptions, settings, laptop/desktop commands, app switch
and recovery after a disposable app closes. Audio onset/quality and braille
require real equipment and consent. Record passed/failed/blocked/not-tested,
reproduction, expected/actual, recovery outcome; redact logs before sharing.
No JAWS proprietary scripts or binaries are collected.

### Hosted acceptance evidence — run 46986980018 (47d80113)
See [run](https://github.com/AllAloud/allaloud/actions/runs/46986980018).
Both native builds, recorded parity, SAPI synthesis, ZIP extraction and
local/spaced/loopback SMB UNC launch/stop checks passed. ARM64 workspace
tests passed. The initial x64 live desktop passed title, focus, tab, dialog,
edit, checkbox focus and checked state; the next Tab reached the slider
instead of the unselected lone radio. Both Chrome and Edge passed seven of
eight original expanded assertions: headings, links, buttons, tables, lists,
forms and checkbox; the landmark check expected the label of a main region,
while actual speech was "main region". The engine's main-region formatting
intentionally omits the name; a separate named ARIA region now tests the
name, with a distinct main-region assertion. A selected two-option native
radio group now tests actual focus and changing selection. No previous
baseline assertion is removed.

ARM64 native fixture stdout confirmed ARM64 STA, PID and shown window handle
66366; process diagnostics confirmed the title. The remaining failure was
foreground acquisition, also seen in both browsers. The speech log announced
the Microsoft account privacy dialog; shutdown succeeded independently.
The runner-image issues [14069](https://github.com/actions/runner-images/issues/14069)
and [14264](https://github.com/actions/runner-images/issues/14264) describe
related hosted desktop interference. The new preflight records foreground
identity and attempts to dismiss only known interfering windows on disposable
GitHub-hosted ARM64 runners; it changes no registry or security policy, and
the real foreground and speech assertions remain mandatory. This remedy
is not yet validated. Unknown windows are not dismissed.

x64 paced navigation: 30/30, p50 81 ms, p95 122 ms, p99 132 ms, zero observed
duplicate matches, peak sampled working set 27.2 MiB, launch to observed hook
338 ms. ARM64 launch to hook observed 196 ms in performance job, but all 30
navigation samples were not reached, so no ARM64 latency percentile is valid.

### Expanded suite acceptance matrix
These are observed first-run results, not claims about the subsequent code.
| Capability | x64 | ARM64 | Follow-up |
|---|---|---|---|
| Native build / parity / SAPI / ZIP checks | pass | pass | independent stages |
| Basic desktop / checkbox | pass | blocked by foreground | preflight pending |
| Radio / slider / multiline | radio failed; others not reached | blocked | revised fixture pending |
| Chrome + Edge basic navigation | 7/8 each | blocked by foreground | named region + main check pending |
| Graceful stop | pass | pass | independently executed |
| Paced focus workload | 30/30 | not reached | repeat; CPU interval sampling added |
| Menus / text navigation / selection / list / tree / grid | untested | untested | Advanced synthetic suite added |
| Explorer / Notepad | untested | untested | isolated temporary document suites added |
| Browser focus/browse / dynamic ARIA | untested | untested | ChromeModes/EdgeModes added |
| Application close/reopen | untested | untested | Recovery added |
| 200 rapid keys / 5000 paragraphs | untested | untested | Storm/LargeDocument added |
| Default endpoint speech onset | untested | untested | separate conditional endpoint probe added |
| Typing echo, actual app switching, Windows Settings, voice/settings UI, profiles | untested | untested | further deterministic work |
| Crash/restart and actual speech interruption | untested | untested | runtime agent coordination required |
| Electron / Tauri | untested | untested | fixture feasibility still open |
| Licensed JAWS/Office, physical audio, braille | local only | local only | authorized local checklist |

Keep timing interfaces additive: current epoch speech-log timestamps and
runtime debug marker remain unchanged. Proposed future monotonic event IDs
must link input, native focus, enqueue, dispatch, interruption and completion;
the runtime agent owns changes to that contract. The storm count is observed
speech, not proof of missed native events. The endpoint probe measures
system-mix onset, not actual audible speech or process-specific rendering.

## Continuation evidence — 46988847928, 10fb6872 (2026-12-03)

This run completed with failures; see
https://github.com/AllAloud/allaloud/actions/runs/46988847928. The preceding
quality-gate run 46986980163 completed successfully on Windows, Linux and macOS.

| Observed capability | x64 | ARM64 |
|---|---|---|
| Native release builds, workspace tests, parity, portable ZIP + local/space/SMB launchers | passed | passed |
| Basic desktop, checkbox, selected radio group and radio change, slider focus, multiline focus | passed | foreground blocked |
| Character/word/line, selection, native list next item | passed | foreground blocked |
| Tree child announcement | failed | not reached |
| Native grid/menu group | not reached | not reached |
| Notepad title and multiline navigation | passed | foreground blocked |
| Explorer title | failed (stale reader title, then Items View announced) | foreground blocked |
| Application close/reopen and recovery | passed | foreground blocked |
| Chrome and Edge basic headings, links, button, table, list, edit, checkbox, main region | passed | foreground blocked |
| Named generic landmark | failed (main region announced instead) | foreground blocked |
| Forms input, ARIA update, browse mode restored in Chrome and Edge | passed | foreground blocked |
| Paced focus workload | 30/30 | not reached |
| 200 guarded key chords, post-workload focus recovery | passed; 96 matching speech entries | not reached |
| 5000-paragraph document | first end heading passed; repeated start assertion failed | not reached |
| SAPI file render | passed | passed |
| Default audio endpoint | blocked, HRESULT 0x80070490 | blocked, HRESULT 0x80070490 |

ARM64 preflight removed the known Microsoft account privacy popup, exposing a
persistent SearchHost "Search" foreground window. Actual fixture and browser
windows existed, but the native front check correctly refused to report success.
Added scoped, exact-process/title Escape/minimize handling for this second
interference; acceptance still pending. This does not close unknown windows
or change registry/security policies. The upstream runner-images issues remain
open. Both architectures have no default audio render endpoint; previously the
PowerShell wrapper inherited the probe's nonzero exit status despite recording
the capability block. The required file-render and new SAPI queue-purge test
remain mandatory. A blocked endpoint does not count as audio acceptance.

### Third implementation iteration (pending native acceptance)
- Independent JSONL fixture focus, selection/value and text mutation observations
  carry UTC ms, QPC ticks/frequency, kind and synthetic label. Paced measurements
  correlate individual fresh speech-log records, with invalid focus timing omitted
  and sample count reported. Storm records actual delivered ordered focus events;
  the count of spoken entries is observational and must not be called event loss.
- Advanced scenarios are independently reset by fixture shortcuts (real OS focus)
  so a tree speech failure does not conceal grid/menu results. Explorer title
  failure no longer suppresses selection. Named landmark assertion remains
  required; capture the synthetic IA2 tree and add a separate navigation landmark.
- Fix large-document measurement: disable auto read-on-load and navigate first
  heading with H after Ctrl+Home. Ctrl+Home alone reads the title by design;
  initial load-time Say All was not a valid response to that key.
- New mandatory tests cover typing echo dispatch and actual native text mutation,
  independent notification delivery, slider state, laptop profile, own dialogs,
  Settings, application switching, forced reader crash, keyboard pass-through,
  and restart. Electron/Tauri fixtures are isolated, pinned and native-PE verified;
  actual framework support is not established until their hosted tests run.
- New SAPI file queue-purge test is a deterministic queued-speech replacement
  check, not active audible interruption. Physical onset and interruption
  remain unavailable on endpoint-less hosts.
- CI cache preserves original compiled SHA, exact native input fingerprint,
  toolchain, image version, machine and executable SHA256. It reseals an
  identical native binary for the current validation checkout, never mislabels
  the original compiled commit. Normal downstream consumers verify the current
  manifest and source inputs. A cache miss compiles; no fallback cache key.
- Consolidated coverage JSON and Markdown report independently records missing
  suite artifacts and all failures; no continue-on-error for mandatory checks.

Runtime coordination: read 3e4f8ba2's runtime-stabilization handoff (bounded
queues, proposed monotonic schema). The lab uses the existing debug key,
event read, event handled stages plus separate QPC fixture markers. Proposed
common stage/correlation format is compatible with the runtime agent's document;
direct agreement and runtime correlation changes remain outstanding. Do not
merge or archive either change prematurely.

No native code or reference corpus was changed by this lab work. Native Windows
builds and fixture builds run on hosted runners; local temporary PowerShell
parser and metadata lock resolution are bounded and removed after use.

## Fourth iteration evidence — 46991810117, 2aa4eb60

The scoped SearchHost remediation allowed real ARM64 accessibility tests:
https://github.com/AllAloud/allaloud/actions/runs/46991810117.
Cross-platform CI 46991809384 completed successfully. Both native workspace
test jobs, both native builds, both parity jobs, both portable package jobs,
both SAPI jobs and the harness/report generation executed. The consolidated
report correctly failed the incomplete mandatory acceptance.

| Capability | x64 | ARM64 |
|---|---|---|
| Notepad, Settings, own UI dialogs, notifications | passed | passed |
| Forms typing, live region and return to browse (both browsers) | passed | passed |
| Native editing, lists, menus and grid navigation | passed | passed |
| Recovery and Alt+Tab application switching | passed | passed |
| Forced crash and keyboard pass-through | passed; restart focus refused | passed; restart focus refused |
| Laptop profile | passed | initial title stale |
| Generic named region at Medium verbosity | failed: fixture expectation inconsistent with setting | same |
| Tree child | failed despite fixture selection | failed despite fixture selection |
| Slider | focus passed, first value change unspoken | earlier title setup failed |
| Explorer | selection passed, title stale | selection passed, title stale |
| Large document | commands sent before virtual buffer loaded | same |
| Electron/Tauri | fixture build/install failed | fixture build/install failed |
| SAPI file render and queued replacement | passed | passed |
| Default endpoint and active audible interruption | blocked | blocked |

Independent paced timing (not audible onset):

| Metric | x64 | ARM64 |
|---|---:|---:|
| Successful / intended focus samples | 30/30 | 22/30 |
| Fixture GotFocus callback to speech log p50/p95/p99 (ms) | 51/76/88 | 52/93/125 |
| Harness command to speech log p50/p95/p99 (ms) | 67/91/102 | 70/139/143 |
| Duplicate matching log entries | 0 | 0 |
| Peak sampled working set | 28254208 B | 38014976 B |
| Average sampled CPU, one core | 8.67% | 11.20% |
| Hook observed after launch | 269 ms | 1130 ms |
| Storm ordered fixture focus events | 200/200 | 200/200 |
| Storm matching speech entries (observational) | 94 | 90 |

ARM64 paced sample 22 was refused by the native guard when WindowsTerminal
hosting wsl.exe took foreground. This is not an input-delivery failure of
the screen reader; the native guard prevented unintended input. New pre-input
remediation handles only recognized WSL windows in the same hosted session,
with no retry of partially injected chords. Unknown focus changes still fail.
A sample with in-action remediation is excluded from latency denominators.

### Resolved fixture/harness causes (changes awaiting native CI)
- Snapshot proves Cedar landmark is an explicitly named IA2 region. Medium
  WebVerbosity intentionally suppresses generic regions (settings.rs).
  Keep default Medium navigation and add explicit High verbosity suites
  on both browsers and architectures, requiring Cedar, Juniper, main and
  backward region navigation. No production default was changed.
- Large document capture was still running when the first keys were issued.
  Actual debug records show NativeControl pass-through; page loaded about
  five seconds later (capture itself 1952/2293 ms). Wait for both page worker
  readiness and engine's two-heading summary, then exercise the documented
  first/last heading commands ten times each, retaining all individual failures.
- Crash restart launched a replacement console reader, stealing foreground.
  Reacquire the synthetic fixture before testing the replacement reader.
  Initial native title and Explorer title tests now require real navigation
  to synchronize focus; still require exact title independently. Prior
  stale-title evidence is retained below.
- Electron 45 npm package no longer installs binary through npm lifecycle
  scripts. Explicitly run its official locked install script, which verifies
  archive checksums, and still verify the PE machine. Capture build errors
  into diagnostics. Tauri 2.9's semver range admitted incompatible 2.12
  runtime with 2.9 Wry; update the synthetic fixture only to coherent locked
  Tauri 2.13.0 / runtime 2.13.0 / runtime-wry 2.13.0 / build 2.8.0.
  Neither fixture version changes production dependencies.

### Runtime agent handoff: concrete regressions to resolve
Do not fix these by removing the mandatory lab checks. Source ownership:
the stabilization agent is concurrently editing event_capture.rs,
events/windows.rs and runtime ingress; no overlapping production edits
are made here.

1. **Value change incorrectly coalesced.** x64 Desktop journal shows Eta
   slider value 1 at 23:16:13.081Z after Right. Debug shows focus at
   23:16:12.938, Right passed through at 23:16:13.057, value_change read
   at 23:16:13.158, then "focus echo not read event=value_change" at
   23:16:13.163. The 300 ms SeenFocus identity-only FOCUS_ECHO filter
   drops a genuine changed value. Compare actual value/state rather than
   identity alone (or narrowly exempt value-changing controls), retain
   the deduplication baseline and test both immediate and paced changes.
   Lab now checks delivery and subsequent controls even if speech fails.
2. **WinForms TreeView child not announced.** Both architectures have
   independent selection of Titan child; the x64 trace log shows a
   focus WinEvent id_object=-4 id_child=2 at 23:16:34.271 followed by
   role=Tree name=Planet tree at 23:16:34.316. Selection is then dropped
   as a focus echo. UIA focus returns the container; inspect the MSAA
   child object and provider selection, prefer a verified TreeItem
   with the correct identity without interpreting an unrelated child.
   Lab now retains a post-failure native focus probe and UIA snapshot.
3. **Stale window title.** Explorer's Insert+T spoke the reader console
   path, even though foreground title matched the synthetic folder;
   its subsequent Items View focus and selection were announced.
   ARM64 startup Desktop/Profile similarly spoke Desktop 1 before the
   first target focus was synchronized. Investigate current foreground
   generation and title on command, not just last native focus state.
   Retain early-transition test evidence and verify title after real
   input synchronization. The stabilization agent's existing generation
   work may address part of this; confirm against integrated native CI.

This fourth iteration deliberately separates host/harness fixes from product
regressions, and retains previous failing artifacts for comparison. The
full lab remains unaccepted pending the new CI outcomes, runtime fixes
and authorized local audible/Office/coexistence checks.

## Fifth iteration evidence — 46994834958, 5d1ab2c2

Native workflow https://github.com/AllAloud/allaloud/actions/runs/46994834958
completed, and full cross-platform CI 46994834310 passed.

- All 12 browser jobs (two architectures, two browsers, three scenarios)
  passed, including explicitly High-verbosity named region navigation.
- Electron 45.6.0 native PE installation and all nine live assertions
  passed on both architectures.
- Tauri 2.13.0 native builds passed. The x64 fixture announced headings,
  links and buttons; ARM64 missed a link while the mode transiently
  switched to NativeControl. Both failed the post-Enter live announcement.
  Previous fixture verification did not independently determine whether
  the DOM action occurred when speech failed.
- All applications (Explorer, Settings, Notepad), reader dialogs,
  keyboard profiles, native notifications, switching and crash/restart
  passed on both architectures. ARM64 initial recovery focus alone
  failed with stale Desktop focus; the x64 recovery suite passed.
- Both sliders delivered values 1 and 2 independently, but did not speak
  either. Both tree fixtures delivered the intended selection, but did not
  speak Titan child. This is not a fixture assertion failure.
- Both native speech file and purge tests passed; endpoint measurements
  remain blocked. Both portable archives and native/parity gates passed.
- x64 exact-cache reuse was observed: build step skipped, manifest resealed
  and verified. ARM64 image/cache combination missed and compiled again.

| Paced workload | x64 | ARM64 |
|---|---:|---:|
| Passed/valid samples | 30/30 | 30/30 |
| GotFocus to speech-log p50/p95/p99 (ms) | 45/51/52 | 52/60/74 |
| Command to speech-log p50/p95/p99 (ms) | 62/67/71 | 70/81/99 |
| Matching duplicates | 0 | 0 |
| Sampled peak working set | 28139520 B | 37556224 B |
| Average sampled CPU, one core | 8.26% | 12.25% |
| Launch-to-hook observed | 308 ms | 298 ms |
| Rapid ordered independent focus events | 200/200 | 200/200 |
| Rapid matching speech entries (observational) | 116 | 74 |

The x64 large document passed all 20 first/last-heading queries; start
p50/p95/p99 15/26/26 ms, end 14/17/17 ms (10 samples each,
command to speech-log publication, not page loading time or audible onset).
ARM64 page capture failed as WSL stole foreground during its readiness
wait, not during the guarded key action. New readiness polling handles
only a known hosted popup, restores the target, and requires the page's
debug marker plus its independently published summary. Native recovery
also now establishes real focus transitions before the title/focus
command. Previous evidence is retained.

### Narrow production fixes and integration
The runtime stabilization branch 4494cf48 independently exempts the
slider from the 300 ms focus echo filter, but the latest lab data exposed
a second cause: the paced value change was captured and converted to
ChangeKind::Value, yet native_focus::change_speech has no Slider case.
Commit b3df0dc3 adds changed-value speech and tests unchanged and absent
values. No change to runtime agent's files was needed.

Commit 91f72af6 adds a narrowly scoped model-level fallback for a WinForms
TreeView focus event identifying a named MSAA outline-item child while
UIA only reports the tree. It does not infer an ordinal, level or label
from child ID. A synthetic unit test checks positive identity, container
focus and unrelated MSAA role. Actual native MSAA role/name availability
and the resulting live speech must still be verified. Do not assume
the unit test proves the original WinForms provider case.

Tauri fixture now uses an external local script under self-only CSP, and
a native document-title-changed callback that updates the actual window
title and records a test marker only for the real DOM action. The live
suite requires both speech and independent activation, and captures the
updated native UIA tree. Speech failure does not suppress the activation
check. Electron/Tauri both wait for virtual-buffer publication before
navigation to avoid the previous mode race. No production UIA activation
implementation is being replaced by a test shortcut.

The runtime agent has acknowledged the earlier lab handoff in
docs/allaloud/runtime-stabilization.md. Its 4494cf48 CI still fails the
catalog check for a new non-spoken password attribute literal
(text_feedback.rs), and its native ARM64 workflow has an outstanding
failure. Keep the agent's branch independent. Use a separate integration
branch for a fixed snapshot of lab + runtime changes, with identical
mandatory tests and provenance. Do not merge either to main or archive
the OpenSpec change before joint acceptance. No physical audio or
licensed-application acceptance can be inferred from these hosted runs.
