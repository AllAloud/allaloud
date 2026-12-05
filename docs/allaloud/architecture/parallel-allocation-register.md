# D0 — parallel implementation allocation and coordination

Common engineering baseline (unchanged):
5575fab4de65464d0c393ae6d1d2ac6b837b1c58.
Read native-parallel-baseline.md, runtime-integration.md, work-packages.csv,
dependency-graph.md and w1-command-runtime-handoff.md. This register is
coordination-only; its later documentation commit is not a new mandatory
engineering baseline. All four allocated branches start at the exact SHA
above; no rebase or additional checkout required. D0 authorizes work now.

## Allocations

Worktree names below are relative to the existing server worktrees root.
Actual initial HEAD for every lane equals the common engineering baseline;
each was checked clean. The founder receives full paths separately.
Generated-output budgets are ceilings, not reserved disk quotas, and include
existing target directories. Update progress/HEAD/evidence at owner
checkpoints through D0, not by editing another lane.

| Lane | Allocated worktree | Implementation branch | Generated local budget | Ownership / strategy |
|---|---|---|---:|---|
| W1-WINDOWS | allaloud-windows-native-migration | openspec/migrate-windows-native-safety | 1.5 GiB | Native Windows adapter and Windows-specific fixtures; hosted x64/ARM64; preserve W0-LAB oracles |
| W1-MAC | allaloud-macos-native-migration | openspec/migrate-macos-native-safety | 1.5 GiB | Mac and AX native adapter, Mac fixtures and packaging; reconcile pilot 252eb385 on own branch, resolve OpenSpec conflicts; hosted ARM64 |
| W1-LINUX | allaloud-linux-native-migration | openspec/migrate-linux-native-safety | 1.5 GiB | Linux adapter and model, X11/AT-SPI fixtures; targeted local/hosted checks, capability-gated Wayland |
| W2-OUTPUT | allaloud-output-policy | openspec/implement-origin-fenced-output | 3 GiB | Shared output policy and admission, tagged callbacks, cancellation, health; first priority for compatible build resources |

All lanes: allocation ready, implementation not yet qualified, common
baseline CI green, native product qualification red. Native lanes may
begin passive acquisition, typed events and native-owner dispatch without
waiting for W2. Active typed interception remains prohibited until the
required actual native ownership and W2 final publication gates pass.
Full corpus remains available in every worktree for exact replay; do not
modify reference data or substitute reduced corpus tests. Shared Cargo
download cache retained; no shared writable concurrent target directory.
Reuse compatible lane-local cache, disable incremental builds where useful,
prefer targeted tests and hosted heavy builds. Coordinate any local build
that would exceed budget or coincide with another heavy build. Keep root
free space at least 5 GiB for heavy compilation; aim to preserve 12 GiB
operational headroom, with W2 priority. D0 alone allocates additional
storage or approves shared cache migration. No development on physical Mac.

## Early W2 interface checkpoint (required before native output adapter convergence)

W2 submits a small reviewable interface patch/proposal to D0 before
full scheduler qualification. Include compile-checked adapter examples
and invariant tests for:
- original command/semantic origin and immutable scope/revision;
- unique output identity, monotonically revoked epoch and bounded admission;
- final publication commitment linearized against revocation, not just
  CommandOutputOrigin::is_current sampled before publication;
- dispatch identity and tagged terminal/native callbacks, no retagging;
- selected modality health and independent cancellation/failure state;
- reject stale submissions/late callbacks and bounded release/accounting.
D0 reviews shared interface additions and publishes one pinned interface
checkpoint for Windows/Mac/Linux. Until then native agents may develop
passive/fixture code and backend adapter prototypes, but must not invent
competing interfaces, queues or schedulers. Interface availability is not
active interception authorization. W2 retains implementation responsibility;
D0 does not implement the scheduler.

## Review sequence and defect ownership

Report exact SHA, changed paths, targeted tests, limitations and next
dependency at each applicable checkpoint: (1) passive native acquisition,
(2) typed provider events, (3) native owner/dispatch, (4) W2 interface,
(5) native output adapter, (6) native keyboard ownership, (7) independent
recovery, (8) exact native platform qualification, (9) combined candidate.
D0 reviews shared executable entry points, manifests/lockfile, shared CI,
layer policy and frozen C0/C1 contracts before overlapping changes.
Use standard portable gates for meaningful checkpoints; run long soaks
at production qualification boundaries, not minor documentation updates.
Do not cancel useful active verification or weaken existing Windows lab
assertions. W3-TEXT and W3-WEB remain canonical later owners.

LAB-P01 ARM64 startup: W1-WINDOWS, shared recovery coordination.
LAB-P02 independent equal-text notifications: W1-WINDOWS and W2-OUTPUT,
D0 correlation interface review; preserve distinct events vs same-action
duplicate evidence. LAB-P03 OneCore: W2-VOICE with W1-WINDOWS.
LAB-P04 launcher: W1-WINDOWS and packaging owner. LAB-P05 initial focus:
W1-WINDOWS with D0 correlation and W2-OUTPUT. All remain OPEN, even if
a later isolated test passes. No automatic closure. See prior defect register.

## Exact baseline CI checkpoint

5575fab4: OpenSpec 47573713891 success; full CI 47573711412 all nine jobs
success, including both extended workloads. Windows 47573716256 failure.
Verified consolidated artifact 15956135220 (SHA256
c756d4b4f08993867b9472417ceb093d8aab8e491b8ab80eb6a81d55b1225064):
68 suites, 57 passed, five failed, two blocked, two not-run, two not-reached;
631 passing assertions, seven failed, six blocked, two not-run, 50
not-reached, 88 informational. Both product gates false. Notification
failed both architectures; LargeDocument readiness/stop failed both;
ARM64 EdgeLandmarks failed. These are additional observations, not
diagnosed root causes. Firefox fixture readiness blocked/not-reached,
no default audio endpoint blocked acoustic tests, console causal probe
not run. W1-WINDOWS investigates native readiness/landmarks with W3-WEB
coordination; preserve gates and independent oracles. No physical or
complete native profile claim. No fresh redundant full CI for this
documentation-only coordination record.

Completed worktree history retained; private research bundle and native
archives verified, no raw evidence or unrelated infrastructure inventory
in this repository. No release, main merge, archive or mixed typed/legacy
activation authorized.
