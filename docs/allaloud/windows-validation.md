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
