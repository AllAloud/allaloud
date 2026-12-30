# Windows, ARM64 and CI baseline

Audited commit 19be9d24, GitHub runs on 2026-12-02:
- https://github.com/AllAloud/allaloud/actions/runs/46975284144:
  Windows gate/Clippy/workspace tests success; integrity success; Linux portable tests
  and native workspace check success; macOS job cancelled (no steps). Overall failure.
- https://github.com/AllAloud/allaloud/actions/runs/46975283846:
  native x64 and ARM64 release builds, machine verification/portable artifacts,
  recorded parity and native speech smoke all successful; ARM64 workspace tests success.
  Both live jobs failed; logs and diagnostics artifacts uploaded. Earlier core run
  46969382941 reported success, but portable jobs are continue-on-error.

Exact parity log lines on BOTH architectures:
```
JAWS spoken parity: 12487/13480 steps match exactly (evidence recorded through the speech recorder voice)
JAWS parity (Ia2): 12818/13414 steps match exactly; 392 accepted divergences not counted (0 scenarios could not run)
```
95.56% history (596 mismatches), 92.63% spoken (993 mismatches). 392 exclusions
are separately reported. These are independently inspected CI executions, not a
new local replay or percentage of functionality. A separate local replay attempt is documented below.

x64 interactive session 2: window-title-hotkey, focused-button, tab-navigation,
native-dialog, edit-focus, web-heading-navigation passed; web-link-navigation
timed out. Source follow-up confirms K selects PlaceMarker (command.rs:571,1309), while U selects an unvisited link (:556,1311). The harness used the wrong key; native success still needs rerun. ARM64 interactive session 2: lab front failed (no visible window's title
contains AllAloud CI Window), before any navigation assertion. Shutdown untested
on both because of fail-fast path. Owner reported ARM64 on Parallels/BlindBase H;
not a substitute for CI or native user acceptance.

## CI next steps
Retain strict format, source scan, clippy, corpus separation, tests; enforce
portable tests and layer/structure checks; make experimental platform jobs
explicit. Build native binaries once per SHA/architecture, upload minimal
hash manifest plus PE machine, run replay/speech/live/package independently
using same artifacts. Record runner image/browser/version, process architecture,
fixture readiness and stdout/stderr, key results, focus traces, fresh speech,
debug log, clean shutdown and timeout. Use synthetic fixtures only. Make no
test green by dropping assertions. Retry only startup readiness, not failed
functional assertion. Add stable scenario IDs, isolated browser profiles,
independent shutdown and crash tests. Keep token read-only, no private
runner on public untrusted PRs, no secrets in diagnostics. Add scheduled
long-running stress only after short mandatory checks are reliable.

## Foundation infrastructure follow-up (not yet native-validated)

The link test now sends U instead of K, preserving its original assertion.
The ARM64 startup test now waits for the exact visible-window lookup rather
than MainWindowHandle, checks early fixture exit, and preserves fixture stdout
and stderr. This targets a readiness hypothesis, not a confirmed ARM64 root
cause. Both changes require native CI rerun; no PowerShell on aiserver.
Added an independently triggered OpenSpec validation workflow pinned to 1.13.0.
No functional tests were removed; independent shutdown and staged artifact
architecture remain pending under establish-windows-validation-lab.

## Local independent replay attempt

`CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2 timeout 50s cargo run --locked --bin allaloud-lab -- parity`
on 31d9d7a7: exit 124 while compiling crates, before replay executed.
No independent local parity result; do not count this as a passing run.
Disk remained 10 GB free and target approximately 1.1 GB. Use same-SHA
hosted replay or a separately budgeted server run for completion.
