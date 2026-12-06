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

## Developer Preview allocation — 2026-12-06

D0 recovered clean authoritative 9701e7e9, fetched origin (0 ahead/behind).
Isolated review source 88d6ac5845cf0896e40bd6e66e2af26e6cb262f8 merges
exact W2 be0488d5 and W3 b3f44ca4 without conflicts; 86d57c5e is an
ancestor, and the authoritative source remains unchanged. W3 exact hosted
47655721393: seven enabled jobs green. W2 nonresident output remains staged,
not end-to-end qualified; later 322e7140 native-ready correction is separate
and not adopted. Mac 2d0c61ac committed attachment evidence is one portable
test covering five cases, not native acquisition or actual speech. No mandatory
native repin. See developer-preview.md and developer-preview-acceptance.csv.

| Lane | Reserved worktree name | Created branch (isolated pin 88d6ac58) | Local generated budget | Exclusive scope |
|---|---|---|---:|---|
| W1-HOST | allaloud-preview-shared-host | openspec/implement-preview-shared-host | 0 until D0 disk allocation | Existing shared host/reducer/executable composition; review Mac staged committed-reading and real writer fixture; no new owner or scheduler |
| W3-TEXT | allaloud-preview-text-review | openspec/implement-preview-text-review | 0 until D0 disk allocation | Existing text/editing/review modules; preserve native adapter ownership; ordinary edits/selection/Unicode and protected content |
| W5-QUALIFY | allaloud-preview-qualification | openspec/qualify-developer-preview | 0 until D0 disk allocation | Independent exact evidence, package checks, accessible runbooks; no runtime or oracle weakening |
| W3-APP-FIXTURES | allaloud-preview-app-fixtures | openspec/qualify-preview-app-fixtures | 0 until D0 disk allocation | Lightweight synthetic app task fixtures, BlindBase-like tasks separate from actual BlindBase; no private source or runtime |

All four sparse worktrees have now been materialized (approximately 20 MiB each). Generated local build budget remains zero; hosted full-corpus CI is required. Full corpus is
approximately 1.4 GiB per checkout, so use hosted CI and sequential/sparse
development checkout allocation only after D0 disk check. Do not share writable
targets or create an additional full clone. Existing native agents stay on
their own worktrees. W3-TEXT has acknowledged ownership and published 3a03e819; W1-HOST is actively developing. W5 and fixture allocations are ready; independent execution is not yet evidenced.

Independent CI 47671491316 (stress and ingress soak enabled), OpenSpec
47671500293 passed, Windows build/live/package 47671617288 dispatched at
exact 88d6ac58. Artifacts engineering-only pending result review and preview
gate closure; no release/activation. W1-HOST reviews staged Mac attachment
without importing unrelated Mac runtime or replacing the existing owner.
W2/W3 retain nonresident end-to-end test ownership. W5 records all blocked
and failed suites, distinguishes hosted from actual audible/physical/manual
tests, and delivers Windows architecture-specific evidence first.

Latest independent engineering evidence: [developer-preview-evidence.md](developer-preview-evidence.md).

## D0 coordinated delivery checkpoint — 2026-12-06 (second integration)

Binding cross-owner assignments and dependency order:
https://github.com/AllAloud/allaloud/issues/6

Prior isolated 88d6ac5845cf0896e40bd6e66e2af26e6cb262f8 is now
independently verified all nine CI jobs green in 47671491316 (including
command stress and controlled extended ingress soak). Native product
matrix 47671617288 remains red. Accept portable foundation only.

New isolated common reference f5276bf28ad80840affb066307a08740cc39c0a4
on integration/review-developer-preview-2 merges exactly:
- W2 b27019d69e6ebd131feca8bbdf51a64ab34812f3: CI 47674038243
  eight enabled jobs green, OpenSpec 47674041158 green; controlled
  nonresident two-pass reading, delayed backing, number words and
  explicit speech forms. No actual native effect or global cursor claim.
- W1-HOST d0cb332ba5b744d04cc7794176063fde3171d2d1: CI 47673692703
  seven enabled jobs green, resolving earlier lint/companion changes.
  Exact initial demand issued once, retained retry, selected unit;
  attachment still cfg(test), not executable composition.
- W3-TEXT 3a03e819e1dc518ab22344f281d7d1c0be352c72: CI 47672382294
  and OpenSpec 47672385631 green; selected Backspace only with exact
  scalar snapshot and collapsed caret. Actual native editing remains open.

All merges clean; exact formatting and diff checks pass. Combined CI
47678222935 (command stress enabled) and OpenSpec 47678231448 dispatched.
Approve compatible isolated development against this candidate, not
production adoption or mandatory repin before exact combined CI.
Preserve 88d6ac58 and accepted 86d57c5e ancestry.

W3-WEB d955bad7 is NOT merged: 47673668973 fails repository no-panic
source policy at review_tests.rs:2081 .expect("original word line").
Owner to replace with fallible assertion retaining exact oracle, run
full strict CI, then submit semantic anchors/forms to D0. Global
coordinate mapping remains restricted to supported original shapes.

W1-WINDOWS 03e6d20a: exact isolated 0db8b47d strict 47673819062 and
both native workspace jobs in 47673821750 green, overall native red.
No conflation of verifier-injected Busy with actual shared writer
contention. Both architectures still fail notifications and LargeDocument;
ARM64 EdgeAddress passed this run, intermittent failure remains open.
W1-MAC 7a500f7f: isolated tag inventory/retirement fixture portable
evidence, native engine and host composition not compiled/qualified.
W1-LINUX b6502bf8: isolated native milestones; independent actual owner
and host integration required. W3-APP 679ed81d: both hosted application
jobs and harness green in 47673659891, full native matrix red. New file
save/rename and untouched sibling checks to be independently inspected.
W5-QUALIFY branch 88d6ac58 ready; no executed W5 checkpoint yet.

Owner directives posted in existing coordination threads:
- Notification #2 https://github.com/AllAloud/allaloud/issues/2#issuecomment-7461500070
- Document #3 https://github.com/AllAloud/allaloud/issues/3#issuecomment-7461501190
- Text #4 https://github.com/AllAloud/allaloud/issues/4#issuecomment-7461502325
- App/browser #5 https://github.com/AllAloud/allaloud/issues/5#issuecomment-7461503654

W1-HOST owns actual executable composition and coordinates original
transaction/directory/native output ownership with platform lanes.
W5 owns independent per-architecture evidence and safe manual protocols.
Prioritize Windows but qualify Mac and Linux independently. No redundant
full legacy matrices before material integration; no oracle relaxation,
budget increase, second owner, activation, main merge or release.
Root free approximately 11 GiB at recovery; existing local generated
budgets unchanged, all new lane heavy verification on hosted CI.
No new agent sessions launched; assignments are published coordination,
not proof of subsequent execution or acknowledgment.
