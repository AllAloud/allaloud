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
