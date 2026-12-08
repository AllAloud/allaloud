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

## D0 coordinated delivery checkpoint — third integration (2026-12-06)

Binding owner directives: https://github.com/AllAloud/allaloud/issues/6#issuecomment-7462536431

Second common f5276bf2 exact CI 47678222935 eight enabled jobs passed,
extended ingress soak skipped. Prior 88d6ac58 nine-job qualification
remains preserved. W5 receipt 18b1fb65 accepted for exact scoped evidence.

Third isolated reference 5979e6d732d5881b7639b7299bd0623e4e9689b9,
integration/review-developer-preview-3, merges:
- W1-HOST fa491321: exact CI 47683042176 passed; opt-in actual sole
  runtime reducer route and issued-demand validation. Not yet wired to
  real native executable owners or qualified as a product.
- W3-WEB f5136253: exact CI 47682568017 passed; original retained pin
  mapping, forms, bounded compact recovery. Earlier no-panic violation
  corrected at ed9b0b0b. Original transfer and authority fences retained.
- W3-TEXT d0eee05f: exact CI 47683229690, OpenSpec 47683233262,
  native focused Windows x64 and ARM64 47683230277 passed. D0 reviewed
  and permits exact unicode-segmentation 1.13.3 and single lock entry
  for isolated review. Native C0 receipt/IME and acoustic coverage open.
- W2 b27019d6 remains in ancestry; 0bdcb2a5 merges earlier common ref.

No conflicts, pinned fmt and diff checks passed. OpenSpec 47685493148
passed; combined CI 47685484847 and focused native editing 47685500261
requested at exact third reference. Isolated compatible development
allowed; no mandatory native repin until exact combined qualification.

Critical dependencies:
1. W2 owns exact original_tag_pending inventory with port/session identity,
   Busy distinct from absence, ordinary policy reaping and no forced
   native release. W1-HOST owns exact withdrawn-tag reconciliation.
2. W3 owns advisory original unclaimed request check and pinned cursor
   mapping. W2 commits global progress only with actual current original
   native terminal/reducer evidence. W1-HOST integrates one owner, no
   duplicate cursor/scheduler or oversized legacy fallback.
3. Windows staged 5a138ab0 handoff; targeted exact ba43e114 47683504683
   and common 89f4a507 47683522064 passed both architecture jobs.
   Integrate platform-source-only delta against third ref with actual
   existing executable and original authority. No wholesale old branch
   merge. LAB-P02, startup/focus and browser prerequisites remain open.
4. Mac ee9380d4 stages real shared owner use, no native execution.
   fa491321 already supplies native demand validation. W2/W3 own
   narrow queries, host owns withdrawal reconciliation; do not apply
   superseded full patch. Authorized CI only, report publication block.
5. W3-APP 4f10bb34 run 47681546648: applications jobs green, expanded
   chess and ChromeModes/EdgeModes failed both architectures. Retain
   independent oracles; reconcile fixture changes with W3-TEXT lab files,
   diagnose exact failures. Real BlindBase separate private/manual.
6. W5 verifies per-case native text and handoff receipts, app failures,
   exact third candidate and upcoming opt-in native executable slice.
   No pass transfer across refs; no redundant unchanged legacy matrix.
7. Linux b6502bf8 unchanged; request current status and native host
   integration, X11 capability gated, Wayland not activated.

Updated issues:
#2 https://github.com/AllAloud/allaloud/issues/2#issuecomment-7462540713
#3 https://github.com/AllAloud/allaloud/issues/3#issuecomment-7462541969
#4 https://github.com/AllAloud/allaloud/issues/4#issuecomment-7462542965
#5 https://github.com/AllAloud/allaloud/issues/5#issuecomment-7462544005

Recovery free space 6.9 GiB. Existing sparse allocations and no new heavy
local builds; preserve 5 GiB floor, hosted CI. Assignments posted, not
claimed as acknowledged or executed after this checkpoint. HOLD product
release; no main merge, production activation, policy bypass, or new
publication. Windows first; Mac/Linux independent.

## D0 coordinated delivery checkpoint — fourth integration (2026-12-06)

Binding directives: https://github.com/AllAloud/allaloud/issues/6#issuecomment-7463606499

Third reference 5979e6d732d5881b7639b7299bd0623e4e9689b9 qualified:
CI 47685484847 eight enabled jobs passed (soak skipped); OpenSpec
47685493148 and native text 47685500261 x64/ARM64 passed. W5 exact
receipt 0ea20a2a accepted as scoped independent evidence. Native text
suite 24/24, Protected 9/9, Notepad 5/5, original ChromeModes 6/6 each
architecture; not a complete DP-03, IME or acoustic qualification.

Fourth isolated reference 4a326aa67ef4c3ee65fbed9b04ca7060a760d330
on integration/review-developer-preview-4 merges c8410b52 W1-HOST
(CI 47688682800 seven enabled passed), including W2 e7f4755b/30cdc9f6
exact tag inventory and terminal anchor, W3 469a2510 (CI 47686977052
passed) sole claim/advisory validation, and W3-TEXT 298845b9 (CI
47688096477, OpenSpec 47688099581, native 47688096047 both arch passed).
D0 permits original text-specific receipt tightening and bounded
observed clipboard feedback for isolated review, not activation.
Prior 3952a779 ARM64 false clipboard announcement and b6baaaa6
protected fixture failure preserved. No merge conflicts; pinned fmt
and diff check passed. Combined CI 47692731057, OpenSpec 47692738864
and native text 47692748195 dispatched; no mandatory native repin until
exact combined qualification.

Critical next work:
- Windows 8b5e37a2 actual executable compiled both architectures;
  47689297891 native host execution failed both with
  SynthesisFailed("0x8004503A"), Disconnected and exit 1. W1-WINDOWS
  and W2 diagnose actual operation and selected route availability
  against real existing native speech qualification; no inferred HRESULT
  cause, fake health, silent fallback, or acoustic claim. Native stream
  evidence and physical audio evidence are distinct. Reconcile exact
  platform delta after correction; no historical branch merge.
- W2 5afea688 locally qualified (owner reports 821 core/303 runtime,
  38 demands with six acquisitions and 32 adjacent reuses). No exact
  hosted result located. Owned original unit/refetch continuation still
  required by W1-HOST; do not adopt the borrowed successor prematurely.
  Preserve original authority, same builder, native terminal and drain.
- W1-HOST c8410b52 same-loop scoped caller-thread entry and exact
  withdrawal contracts now reconciled. Integrate owned continuation
  and actual existing platform executable owners; no second runtime.
- W3-WEB advisory only before sole reserve; original reserved credit
  survives Busy, foreign install cannot withdraw original. Assist W2
  global terminal and W3-APP independently observed DOM action effects.
- W1-MAC beae9b80 / local 28dbb20e portable helper 29/29 and common
  caller-thread placement 1/1 reported; Apple SDK/native cfg not
  compiled. W1-HOST executable fixture invocation and W2 selected
  AVSpeech health required. Normal authorized CI only; earlier
  publication block must not be bypassed or retried via alternate route.
- W1-LINUX a7563abb owner local lifecycle/driver/PCM evidence advanced.
  W5 inspect exact receipts; general native X11 object/window authority
  unresolved, no heuristic positive C1 grant. Fourth platform-only
  attachment, guarded existing allocations, no Wayland activation.
- W3-APP 4f41ee45 targeted 47686916202 fails both arch chess and
  Chrome/Edge forms/action. Trace narrows independent repeated
  notification loss to before Windows event publication, not proven
  exact filter. W1-WINDOWS/W2 own causal identity; preserve same-action
  dedup and exact oracles. W3-WEB/native owners investigate DOM link
  effect. No fixture weakening, actual BlindBase separate.
- W3-TEXT actual registered typed action and independent composition
  remain open; W5 independently verify fourth native/portable evidence,
  previous failures and native executable/expanded app results.

Issue updates:
#2 https://github.com/AllAloud/allaloud/issues/2#issuecomment-7463610928
#3 https://github.com/AllAloud/allaloud/issues/3#issuecomment-7463611982
#4 https://github.com/AllAloud/allaloud/issues/4#issuecomment-7463612941
#5 https://github.com/AllAloud/allaloud/issues/5#issuecomment-7463614075

7.4 GiB free at recovery. No new heavy local allocation, preserve 5 GiB
floor and existing work. Windows first; Mac/Linux independent. No
production activation, main merge, release, policy bypass or budget/
oracle relaxation. Assignments published, not yet independently confirmed
as acknowledged/executed. Product HOLD.

## D0 coordinated delivery checkpoint — fifth integration (2026-12-06)

Binding directives: https://github.com/AllAloud/allaloud/issues/6#issuecomment-7464396237

Fourth common 4a326aa67ef4c3ee65fbed9b04ca7060a760d330: exact
CI47692731057 eight enabled jobs passed (soak skipped), OpenSpec
47692738864 and native text47692748195 x64/ARM64 passed. W5 9620bb10
accepted as scoped independent evidence; no complete product gate.

Fifth isolated reference ce3c240ea7d4f4b3494a9b78779221b465006f75
on integration/review-developer-preview-5 merges W1-HOST b9c65ca9
(CI47695257470 seven enabled passed) exact original replacement
retirement/controlled owner and W3-WEB 50b4e4f8 (CI47694894656 passed)
original same-page native link action. No conflict, fmt/diff green.
Combined CI47697901736 command stress enabled, OpenSpec47697911726
dispatched; no mandatory repin before combined qualification.

Critical next work:
- Windows cf80cb02 native47695995520 fails actual executable both arch.
  Default render endpoint absent 0x80070490, original GetOutputStream
  0x8004503A. Explicit controlled file stream position advances 0 to
  136536, native status/result success, done event signaled, but no
  genuine START/END. Physical endpoint absence and native event delivery
  are separate. W1-WINDOWS/W2 diagnose original event source/registration/
  consumption; no inferred terminal, artificial callbacks, deadline
  relaxation or acoustic claim. Preserve exact failed runs.
- W2 branch 5afea688 unchanged. Owned original unit/refetch continuation
  is critical path; same W3 nonclone builder and original session/credit,
  short polls, exact terminal/drain. No new cursor/scheduler or API
  duplication. Publish independently qualified successor or explicit blocker.
- W1-HOST b9c65ca9 reconciled; Mac local executable 47fc7583 refuses
  unsupported independent input witness/AVSpeech health. No invented
  layout/composition/authority, preserve exact End vs Unknown and drain.
- W3-WEB/W3-APP: 50b4e4f8 exact native action routing correction now merged;
  apply source delta against reconciled fixture 91bd6712 and qualify
  unchanged DOM/foreground/title/checkbox/submit effects on both arch.
  No native effect inferred from accepted request. Record actual runner
  focus displacement without replay. Notification diagnostics 4145de46
  need independent original occurrence and predicate checks; no fake
  causal identity or text-only dedup.
- W3-TEXT df262029 excluded: CI47696162514 Windows cmp_owned failure,
  native47696148162 both setup Object[] -> System.Uri conversion failure,
  actual registered effects not reached. Correct strict lint, scalar
  URI/setup, MTA, joined drain, plan registration without weakening.
- W1-MAC 0bf298f0 local 47fc7583: 33 portable helpers and two placement
  passes scoped; unoptimized gesture test stack overflow preserved.
  Apple native target not built; no witnessed modeled input/selected
  route health. Authorized qualification only, no publication bypass.
- Linux 6ce09772 scoped SSIP independent client/cancel evidence to W5;
  actual fifth platform owner attachment, original native tag drain,
  positive X11 object/window authority unresolved. Wayland disabled.
- W5 verifies all exact failures and fifth qualification, scoped Mac/
  Linux evidence and per-platform gates. No package promotion or pass
  transfer across refs.

Issue updates:
#2 https://github.com/AllAloud/allaloud/issues/2#issuecomment-7464401150
#3 https://github.com/AllAloud/allaloud/issues/3#issuecomment-7464402381
#4 https://github.com/AllAloud/allaloud/issues/4#issuecomment-7464403586
#5 https://github.com/AllAloud/allaloud/issues/5#issuecomment-7464404803

Recovery free space 9.6 GiB; no new heavy local build allocations, 5 GiB
floor preserved. Exact refused source edits require operator authorization
via allowed mechanism; no bypass. Windows first; Mac/Linux independent.
No activation, main merge, release, budget/oracle relaxation. Assignments
posted, not claimed acknowledged/executed. Product HOLD.

## D0 coordinated delivery checkpoint — sixth integration (2026-12-06)

Binding directives: https://github.com/AllAloud/allaloud/issues/6#issuecomment-7465400664

Fifth common ce3c240ea7d4f4b3494a9b78779221b465006f75 passed exact
CI47697901736 eight enabled (stress included, soak skipped), OpenSpec
47697911726. W5 79bb77a3 accepted as scoped independent evidence.

Sixth isolated reference 1c65c13a81dd530ca816d6e35138496d31877893 on
integration/review-developer-preview-6 merges:
- W2 edd23a17 exact CI47702037762 eight enabled passed, OpenSpec
  47702041386 passed; narrow owned continuation predecessor19e36d98
  exact CI47701010936 passed. Same original unit/builder, short
  context, single exact refetch, native terminal global anchor.
- W1-HOST ba19d7b5 exact CI47701035558 seven enabled passed; Mac owner
  independently reproduced unoptimized stack correction, no stack increase.

No conflicts, fmt/diff passed. Combined CI47704822784 command stress
enabled, OpenSpec47704832940 dispatched. Compatible isolated integration
approved; no mandatory repin before exact combined qualification.

D0 accepts scoped native browser effect milestone: 8de61184/47701051383
and independent f2ba8747/47700960224 both architecture jobs passed.
W5 case-level verification required; retain historical failures and
source-specific evidence. W3-APP reconcile fixture-only delta without
replacing full acceptance workflow with browser-only workflow.

Critical next:
- W1-HOST apply staged owned-continuation integration to sixth, compile
  and qualify actual FocusRouteDriver original two-line/eviction/refetch/
  writer Busy/terminal/stop/drain, stable API for native owners. W2/W3
  review original builder Option transfer/rejoin and exact terminal.
- Windows f22616a8 native47701014309 FAIL both despite correct configured
  interests, zero queued events/signals; PCM/done/status not START/END.
  Stop unchanged file-route mask/deadline churn. W2/native owner need
  documented supported actual event mechanism or authorized Windows
  environment with render endpoint; report concrete prerequisite.
- Notification 08d7ad93/47701172947 repeat gates fail both. ARM64 Chess
  four original ordinals, compatibility publish1/suppress3; ChessHidden
  two, publish1/suppress1. Actual suppression localized for those
  fixtures, ordinal not semantic causal identity. ARM64 Notification
  observation incomplete. W1-WINDOWS/W2 correct causal occurrence,
  preserve same-action coalescing and Settings parity. Refused custom
  provider edit requires authorized operator approval, no bypass.
- W3-TEXT 94670c87 CI47702996014/OpenSpec47702999218 green, native
  47702996489 fails typed select/replace/active on both, unknown
  composition refusal passes. Full native-red branch excluded.
  Submit narrow independently qualified fail-closed/common clipboard
  delta; actual original native caret and composition proof required.
  Ordinary inherited editing remains eligible only on its own evidence.
- Mac 93a22c85 local evidence and ba19d7b5 unoptimized pass scoped.
  Apple SDK compile, independent input witness and selected route
  health remain open. No publication restriction bypass or founder Mac.
- Linux defac239 fifth attachment and scoped SSIP descriptor drain
  evidence acknowledged. D0 permits narrow isolated sixth extraction
  of same qualified charged SharedBinding/StorageGuard/pidfd/negative
  observer and exact source-verified proposed zbus/zvariant patch stack
  subject to existing authorized execution, provenance, lock review and
  independent tests; no production adoption or budget change. No
  runner allowlist change/bypass. W3 review credit, W2 route/terminal
  backing; positive X11 authority and independent input witness open.
- W5 independently verify exact new results and per-platform ledger,
  no repeated unchanged full native matrix or cross-ref pass transfer.

Issue updates:
#2 https://github.com/AllAloud/allaloud/issues/2#issuecomment-7465405347
#3 https://github.com/AllAloud/allaloud/issues/3#issuecomment-7465406493
#4 https://github.com/AllAloud/allaloud/issues/4#issuecomment-7465407698
#5 https://github.com/AllAloud/allaloud/issues/5#issuecomment-7465408623

Recovery 9.9 GiB free, preserve 5 GiB floor and existing budgets,
hosted CI first. No new heavy local builds, activation, main merge,
release or budget/oracle relaxation. Assignments published, not
claimed acknowledged/executed. Product HOLD.

## D0 coordinated delivery checkpoint — seventh integration (2026-12-07)

Binding directives: https://github.com/AllAloud/allaloud/issues/6#issuecomment-7466565058

Sixth common 1c65c13a81dd530ca816d6e35138496d31877893 passed exact
CI47704822784 eight enabled (stress included, soak skipped), OpenSpec
47704832940. W5 bd5a9850 accepted as scoped independent evidence:
72 native browser assertions across two runs, not whole DP-06.

Seventh isolated reference a34fd2441fc5a73a44f71d170b23627bd1deba3d
on integration/review-developer-preview-7 merges:
- W1-HOST 58ca5b17 CI47709973205 seven enabled passed; actual
  common plain host attachment, original builder/terminal and early
  retirement. Native provider integration remains distinct.
- W3-TEXT af9f555f CI47709840757/OpenSpec47709843721/native47709846507
  both architecture jobs passed; scoped clipboard correction and
  independent actual copy/cut feedback (46 assertions per arch).
  Full native-red typed branch remains excluded.
- W3-APP 437d36a7 fixture-only delta; original full baseline workflow
  and Cargo.lock byte-identical. Expanded application assertions retained.

No conflicts, fmt/diff passed. Combined CI47712948983 stress enabled,
OpenSpec47712956862, native text47712963643 and browser47712971675
dispatched at exact seventh. Compatible isolated development permitted,
no mandatory repin before combined qualification.

Infrastructure blocker confirmed: exact Windows cc8e753e native
47711067192 failed both architectures with active_render_endpoints=0,
default endpoint 0x80070490, original GetOutputStream 0x8004503A.
Repository-visible self-hosted runners count=0. Stop repeat hosted
endpoint/file-route experiments. W1-WINDOWS/W2 prepare exact native
runbook for authorized non-founder interactive x64 and ARM64 hosts
with supported active render endpoint/installed SAPI voice, genuine
original events, stop/drain and acoustic witness. No provisioning,
driver installation, default change or founder Mac use without approval.
D0 surfaces infrastructure dependency to founder.

Notification remains independent P0: both chess variants prove
compatibility suppression (4/1/3 and 2/1/1), x64 Notification 2/1/1.
Empty activity and stale original observation ticket do not prove
causal identity; preserve freshness, independent repetition, same-action
coalescing and Settings parity. W1-WINDOWS/W2 correct supported scope;
W3-APP independently verify. Exact refused custom fixture script/hash
and authorized execution prerequisite required, no bypass.

Other owner directives:
- W1-HOST stabilize accepted plain API, help actual native attachment,
  exact final unit/verified End and delayed backing retirement; no
  speculative redesign or second owner.
- W3-TEXT prioritize safe independently qualified ordinary editing;
  new typed C0/IME experimental route stays disabled until original
  native caret/composition and actual effects qualified. No invented Idle.
- W3-APP retain expanded fixture assertions, targeted seventh
  qualification after merged harness; real BlindBase private/manual.
- Mac 85de853e exact UTF8 destination seam portable only; native SDK,
  original independent input and selected AVSpeech health/terminal
  remain blocked. Exact normal operator authorization for prior
  publication restriction needed; no alternate route.
- Linux 4ab48f15 stock lib pass, 2d00fa85 exact charged extraction
  source only, patched overlay not compiled. Need approved exact
  overlay/lock/command execution under native supervisor; historical
  runner allowlist unchanged, no bypass. W3 credit/mapping, W2 exact
  selected SSIP backend retirement, input witness and X11 authority
  remain separate. Wayland disabled.
- W5 verify exact host/clipboard and seventh runs, endpoint failure
  and per-platform gates, no cross-source pass transfer.

Issue updates:
#2 https://github.com/AllAloud/allaloud/issues/2#issuecomment-7466569126
#3 https://github.com/AllAloud/allaloud/issues/3#issuecomment-7466570169
#4 https://github.com/AllAloud/allaloud/issues/4#issuecomment-7466571059
#5 https://github.com/AllAloud/allaloud/issues/5#issuecomment-7466571999

Recovery 6.7 GiB free; preserve 5 GiB floor, no new heavy local
allocation/full checkout, hosted CI. Windows first, Mac/Linux
independent. No activation, main merge, release, budget/oracle
relaxation, unapproved infrastructure or policy bypass. Assignments
posted, subsequent execution not yet verified. Product HOLD.

## D0 coordinated delivery checkpoint — eighth integration (2026-12-07)

Binding directives: https://github.com/AllAloud/allaloud/issues/6#issuecomment-7475652507

Seventh a34fd2441fc5a73a44f71d170b23627bd1deba3d passed exact
CI47712948983 eight enabled (stress included, soak skipped), OpenSpec
47712956862, native text47712963643 102 assertions and browser
47712971675 36 assertions. W5 d6fb08c4 accepted as scoped evidence.

Eighth isolated f1d3f8ab2f951f9946c865421710dacf3b6d6976 on
integration/review-developer-preview-8 merges:
- W1-HOST 5694c9fd exact CI47714005454 seven enabled passed; actual
  controlled delayed backing/stop, Busy terminal and exact original
  release/retry. Controlled 512-byte payload excludes wrapper overhead.
  No production API change or physical allocation bound claim.
- W3-TEXT 46b364c7 exact CI47714505032/OpenSpec47714507611/native
  47714510427 both architecture jobs passed; ordinary correlated
  unstructured removal requires actual contiguous removal/caret and
  unchanged surroundings; paste/undo require observed change.
  Structured/browser/replay unaffected. Preserve 13 additional IDs.

Clean merges/fmt/diff, original Cargo.lock and baseline-build unchanged.
Initial formatting transport timeout resolved by read-only retry.
Combined CI47776248007 stress enabled, OpenSpec47776257822, native
text47776267528 dispatched. No mandatory repin before combined green.

Critical delivery:
- W1-HOST/W2 freeze stable shared API, assist native owners, qualify
  actual health-loss cooperative drain or retain uncertainty. No more
  speculative renderer/architecture/duplicate fixture work.
- Windows 46f4c38e exact47714396035 x64/ARM64 build-only PASS; actual
  endpoint remains BLOCKED. cc556c5b runbook/script delivered. Need
  approved interactive non-founder native x64/ARM64, active supported
  default render endpoint, installed SAPI voice and independent acoustic
  witness. No repeated hosted endpoint, infrastructure changes or
  founder Mac. Actual native stream, interruption and drain unqualified.
- Notification independent P0. Review-only 7088e1d2 script hash
  ad2ccab78f45ce11025d0a6231c29527746cf449634e81a14f8c3a2d64909c9a
  recorded; earlier refusal not bypassed. Exact operator authorization
  through normal permitted mechanism needed, not granted here.
  Private deliberate activity lineage fixture cannot prove stock
  empty-activity/stale-ticket causality. W1-WINDOWS/W2 continue supported
  stock correction. W3-APP inspect conflicting independent chess count
  oracle, correct per-action identity preserving delivery, rewind,
  repeat, source counts and same-action coalescing.
- W3-TEXT ordinary scope accepted, new typed C0/IME remains disabled.
  Only demonstrated ordinary regression fixes; W5 inspect exact cases.
- W3-WEB review Linux corrected extraction. Current 723daadf operator
  request premature: malformed native-tests tail, separate retained
  range case missing, postclaim lifetime and pre-reservation capacity
  need correction. Regenerate exact source/lock/receipt and request
  before normal operator approval. No known-malformed execution,
  historical runner changes, alternative runner bypass or Wayland.
- Mac d3e18219/local df7dcb9e source compatibility only; exact normal
  publication request and approved Apple Silicon environment needed.
  Independent input/AVSpeech health and terminal/drain open. No
  denied-publication retry, alternate transfer or founder Mac.
- W5 independently verify eighth and native per-case ordinary text,
  build-only classification, operator prerequisites and 52 gates.
  W3-APP finish private real BlindBase protocol and safe stop/rollback.
  No unchanged full native matrix, package promotion or pass transfer.

Issue updates:
#2 https://github.com/AllAloud/allaloud/issues/2#issuecomment-7475660624
#3 https://github.com/AllAloud/allaloud/issues/3#issuecomment-7475662307
#4 https://github.com/AllAloud/allaloud/issues/4#issuecomment-7475664167
#5 https://github.com/AllAloud/allaloud/issues/5#issuecomment-7475665775

Recovery 6.1 GiB free; preserve 5 GiB floor, no new heavy local
allocation, hosted CI. Windows first, Mac/Linux independent.
Assignments posted, execution not yet verified. Product HOLD.
No activation, main merge, release, infrastructure purchase,
budget/oracle relaxation or policy bypass.

## D0 founder native-testing authorization — 2026-12-07

Owner explicitly authorizes the founder's Apple Silicon macOS and
Windows 11 ARM64 Parallels guest via Remote Desktop Commander for actual
native testing when needed. Supersedes non-founder-only testing for
these two environments, not development or routine build restrictions.
Binding coordination: https://github.com/AllAloud/allaloud/issues/6#issuecomment-7475795133

Read-only remote preflight confirms Mac online, arm64, macOS 27.0.1,
Parallels CLI available, Windows 11 guest suspended. Guest connection,
audio and actual native execution not yet verified. No application
started, guest resumed or settings changed.

One D0-coordinated test slot at a time, exact sealed artifacts from
aiserver/hosted CI, bounded synthetic fixtures, dedicated temporary
test workspace, independent emergency stop, no production activation,
persistent startup, elevation, unrelated data or incumbent reader
disablement. Restore test environment afterward. No local development,
routine build or heavy qualification; if an Apple-native test build
cannot otherwise be supplied, request specific authorization first.
No private host identifiers, paths or user data in public evidence.
Actual speech, input, coexistence, rollback require independent witness.
Windows ARM64 guest is not a substitute for native x64 acceptance.
Prior unrelated policy refusals/publication remain subject to their
original authorized review; no bypass.

W1-WINDOWS/W2 prepare exact ARM64 sealed native binary and standalone
fixture/run instructions. W1-MAC prepare exact Apple Silicon hosted
native artifact and fixture; normal authorization for prior denied
publication and independent input/AVSpeech evidence still necessary.
W5 owns exact qualification and independent evidence; W3-APP prepares
private actual BlindBase synthetic task protocol. D0 coordinates access,
guest readiness and bounded safe execution, not parallel agent access.

Aiserver 5.2 GiB free at latest preflight; 5 GiB hard floor.
Eighth OpenSpec47776257822 and native text47776267528 passed; combined
CI47776248007 still running at inspection. Release HOLD unchanged.

## D0 coordinated delivery checkpoint — ninth integration (2026-12-07)

Binding directives: https://github.com/AllAloud/allaloud/issues/6#issuecomment-7476598383

Eighth f1d3f8ab2f951f9946c865421710dacf3b6d6976 exact CI47776248007
eight enabled passed (stress included, soak skipped), OpenSpec
47776257822 and native text47776267528 128 assertions passed across
both architectures. W5 a2540a47 accepted as scoped evidence.

Ninth isolated 3d788583b7f5971d9ee40cb243d980cdb2903404 on
integration/review-developer-preview-9 merges:
- W3-TEXT 41ed1c6f exact CI47780111020/OpenSpec47780116877/native
  47780122245 pass; retired anchor and grapheme-safe review correction.
  Inherited native suite not proof of each new portable edge.
- W3-APP f5641ad6 two-file per-action oracle; review21bed508 exact
  portable47780014261 passed. Optional review workflow excluded.
  Four historical real journals still reject false repeat pass.

Clean merges/fmt/diff; Cargo.lock and full baseline workflow unchanged.
CI47782782934 command stress enabled, OpenSpec47782795508 dispatched.
No mandatory repin before combined green. W1-HOST fa2b4ef6 excluded:
CI47779979904 Windows existing committed_host_reading_retains_exact_
demand_under_writer_contention fails at line841; owner diagnose and
preserve oracle, no retry-only fix. Stable accepted host unchanged.

Founder test readiness:
- Remote Commander Mac connection verified. Windows 11 guest running.
  Read-only current-user Parallels preflight confirms native Arm64 OS
  and process, session1, interactive, three installed SAPI voices.
  PowerShell7 unavailable. No install, elevation, setting change,
  binary transfer or AllAloud execution. Actual endpoint, Chromium,
  DLL/runtime, incumbent coexistence and independent stop unverified.
- Corrected Windows8490956f exact build-only47781316771 both arch
  pass. ARM artifact16041928184 archive5893748 bytes, GitHub digest
  4094f3258b241a4560f6ab8d512e562eebc79bec13c78d345f0d795afb552160;
  x64 artifact16041139881 digest
  9f46ebb4ff6c385354e981410b6083c37e3a7d0c0b4af05ea7926493bce798b6.
  Both prior cd29b0ff artifacts superseded, HOLD no guest use.
- W1-WINDOWS qualify existing Windows PowerShell5.1 no-build runner,
  verify owned independent emergency stop in actual current-user
  session. No install. W2/W5 independently review corrected exact
  archive/exe/runner/manifest, safe-stop delta and startup safety.
  D0 reserves first completion-only slot after review, no concurrent
  access. Interruption follows reviewed completion; acoustic/physical
  independent. Native x64 separate.

Other gates:
- W1-HOST/W2 correct actual failed Windows contention regression and
  pre-reducer startup drain, no speculative redesign.
- Stock notification identity still unresolved; per-action oracle
  correction not runtime fix. Prior denied proposal remains review-only.
- W3-TEXT typed C0/IME disabled, no speculative expansion.
- W3-APP actual BlindBase private synthetic protocol after safe slot,
  exact build and independent witness.
- Mac b84aa5f9/local c12f6925 source-only monitor-fault drain and
  original invocation/progress/terminal/anchor oracle. Prior denied
  publication still needs normal authorization; hosted sealed Apple
  Silicon artifact, independent input/AVSpeech gates remain.
- Linux e446e11f/290a90a4 corrected retained range and postclaim
  refusal, four native selectors, exact receipt. W3 independent source
  review before normal operator execution approval. W2 negative health
  must prevent new invocation, even on Busy; release witness cannot
  block/reenter wire mutex. No runner allowlist change or bypass,
  production lock adoption or Wayland.
- W5 verify source-specific ninth and corrected Windows artifact,
  actual native readiness, failed host regression and all gates.
  No unchanged full matrix or cross-ref pass transfer.

Issue updates:
#2 https://github.com/AllAloud/allaloud/issues/2#issuecomment-7476604624
#3 https://github.com/AllAloud/allaloud/issues/3#issuecomment-7476606244
#4 https://github.com/AllAloud/allaloud/issues/4#issuecomment-7476607813
#5 https://github.com/AllAloud/allaloud/issues/5#issuecomment-7476609359

Recovery 14 GiB free; preserve 5 GiB floor. Development/builds aiserver
or hosted only. No founder build, activation, main merge, release,
infrastructure purchase, policy bypass or oracle relaxation. Assignments
posted, subsequent execution not yet verified. Product HOLD.

## D0 coordinated delivery checkpoint — tenth integration (2026-12-07)

Binding directives: https://github.com/AllAloud/allaloud/issues/6#issuecomment-7477316759

Ninth 3d788583b7f5971d9ee40cb243d980cdb2903404 exact CI47782782934
eight enabled passed (stress included, soak skipped), OpenSpec47782795508
passed. W5 78ea1b74 scoped evidence accepted.

Tenth isolated 33f087fb0f5979ed3fdbfd19d10deac27e3beba9 on
integration/review-developer-preview-10 merges 398e12eb, including
original startup drain and exact contention fixture correction.
CI47784281693 seven enabled passed. Prior fa2b4ef6 failed Windows
evidence preserved; original expiry cause not proven. Actual lock
probes, same current original context renewal, unchanged state epoch,
exact Busy/tag/anchor assertions retained. No deadline increase.
Clean merge/fmt/diff, Cargo.lock/baseline workflow unchanged.
Combined CI47787549606 stress enabled, OpenSpec47787563679 dispatched.
No mandatory repin before combined qualification.

Founder guest actual preflight (D0):
- Native Arm64 current-user interactive session1, PS5.1.26100.9974.
  Three SAPI voices, one audio output, default SAPI AudioOutput available;
  not actual independent MMDevice/render or acoustic evidence.
- VCRUNTIME140 present, Edge installed under ProgramFiles(x86).
  Chrome absent at both program-file paths, LocalAppData and registered
  app path. Current exact fixture requires Chrome; no reader execution.
- Benign independent Process handle preflight: fixed native PowerShell
  sleep child, verified original full image/creation/session, killed
  only owned child, WaitForExit 4ms, original handle exited. This is
  same-current-user controlled handle proof, not actual reader shutdown
  or dedicated independent console witness.
- No AllAloud binary transferred/executed, no local compile, install,
  elevation, system configuration or incumbent reader change.

D0 independently downloaded and verified corrected PS5.1 ARM reseal
16044301232 (bb77d146, workflow47785008823 both arch 7 benign cases).
Archive5896126 SHA256
c19870a93edfd7d84c2c09f468c4e891c364937117fae05e0ade95a913bc3218;
CRC all good, native PE aa64, exe14611456 SHA256
c6b32fcc5fb0b45b5637d38fae2959b98fe9f0f0d7b71e541db4839ee79366a1;
runner7365 SHA256
d8205439a4965b5414f75fe2417c5672a80c2bd21c60309aa79b89a4b94acdb1;
receipt ec7d3118b0c5eff951a52f6f7861b9af29509a96bd20f78362896cf9dd0a3850.
Manifest reader8490956f, common eighth, runner bb77d146,
build/source passed, native_execution not-run. Prior null-exit
failure47784395525 preserved. Build-only accepted; no guest readiness.

Priority:
- W1-WINDOWS/W3-WEB/W3-APP qualify explicit opt-in existing Edge
  private original IA2 fixture on hosted both arch, preserve Chrome
  and exact original provider/acquisition/refetch/cleanup oracles.
  No automatic fallback, external executable injection, profile reuse,
  installation or default change. Exact sealed no-build PS5.1 successor,
  W2/W5 independent verification, D0 first completion-only slot.
  Actual independent console and original process stop witness required;
  acoustic/physical separate, x64 native remains separate.
- W1-HOST stable API, accepted startup drain limited scope;
  partial pre-EventSource::start resources native-owner responsibility.
- Mac 4024fb53/local e4b309d4 idle owner cleanup source-only. Native
  SDK/fixture artifact and normal prior denied publication approval
  outstanding, independent input/AVSpeech gate, no bypass/local build.
- Linux 3b2c7ca3/11c3299b source health-before-dispatch and release
  witness outside mutex; separate original Arc identity713c28da.
  W3 metadata-to-GetText fence gap7476784520 requires correction:
  same original credit/destination/current lease after metadata and
  immediately before native content; no content call on Busy/Stale/
  Protected or repeat invoked call. Regenerate exact receipt/selectors,
  independent W3/W2 review before normal authorized execution.
  No historical runner changes/bypass, production lock or Wayland.
- W3-TEXT stable ordinary/review, typed C0/IME excluded.
- W3-APP actual private BlindBase subsequent D0 slot, stock notification
  correction remains P0 independent. No previously denied proposal
  execution or inferred causal identity. W5 verify exact artifacts,
  tenth CI and per-platform gates; no unchanged full matrix.

Issue updates:
#2 https://github.com/AllAloud/allaloud/issues/2#issuecomment-7477324274
#3 https://github.com/AllAloud/allaloud/issues/3#issuecomment-7477326124
#4 https://github.com/AllAloud/allaloud/issues/4#issuecomment-7477328124
#5 https://github.com/AllAloud/allaloud/issues/5#issuecomment-7477329917

Disk14GiB, preserve5GiB floor. All development/builds aiserver/hosted.
No founder build, activation, main merge, release, purchases, policy
bypass or oracle relaxation. Assignments posted, subsequent execution
not verified. Product HOLD.

## D0 coordinated delivery checkpoint — eleventh integration (2026-12-07)

Binding directives: https://github.com/AllAloud/allaloud/issues/6#issuecomment-7485192335

Tenth 33f087fb0f5979ed3fdbfd19d10deac27e3beba9 exact CI47787549606
failed RustSec; other seven enabled passed (stress included, soak
skipped). OpenSpec47787563679 passed. W5 3bd85384 independently
verified audit log146521429234: RUSTSEC-2026-0649 serde_json1.0.154,
fixed >=1.0.157. Prior lock unchanged, no startup-correction causality.
Actual Windows startup and contention tests pass, runtime311/0/3
ignored. Isolated startup scope accepted, full tenth not qualified.

D0 executed targeted cargo update -p serde_json --precise 1.0.157
on aiserver. Only package version/checksum two lines changed in lock,
all other dependency edges unchanged; no ignore or audit weakening.
Eleventh isolated common06ed16672df4b7aa38647104d86d76d5b82e5968 on
integration/review-developer-preview-11, direct child tenth.
Combined CI47842244996 stress enabled, OpenSpec47842260678 and native
text47842275225 dispatched; exact RustSec job already passed at
inspection, combined pending. New artifacts MUST use patched lock;
historical vulnerable pins evidence-only, no founder execution.

Windows actual Edge milestone: 45cd7957/47805412741 both architecture
jobs passed original 5000 paragraphs/10001 nodes/20002 pages,
complete-root pre-pin readiness, actual refetch/coverage/End/charge/
cleanup and PS5.1 wrapper. Independent small773ac94f/47806137505
both passed. Earlier actual1086 partial-root failure47804005951
preserved; no deadline change, post-pin retry or smaller substitution.
D0 independently downloaded ARM archive16053798662:
5912683 bytes SHA256
4115609d68aa5b5164b3c6dbacdfc6ead48eb75d700bb88ef3e3212ca9eab6dd;
CRC and six members verified, native PE aa64, exe14650880 SHA256
4590bba96913f3ccbe0027a5a757f4388e720187fe4a770e37d1c28bcdae0850;
runner4f85ceb2cc7377837988d7d9e5116edaee8f15284377b6e65c2f860e367609c8;
browser611b42ac92ca99a157d0a7c1c835530e044dace17a389cf5aa4a5fbc67ad22c0;
wrapper3967ba464c2389dc09f21b2c317cb38b319f7bef3d7cb494a500c6848eef83e1.
Manifest source45cd7957, eighth common f1d3f8ab and vulnerable old
lock confirmed, native_execution not-run. Evidence-only; HOLD binary.
D0 dry merge-tree06ed1667+45cd7957 conflict-free. Windows owner
assigned exact platform reconciliation, patched lock, hosted Edge
native gates/wrapper/sealed new artifacts and audit. No endpoint
retry, old executable reuse, installation or founder local build.

Other gates:
- W1-HOST stable accepted isolated startup scope, native owner handles
  partial pre-EventSource::start cleanup. No speculative changes.
- W1-MAC3051a7c6/local70893054 no-speech unused owner regression
  source-only. W2 review; patched platform lock with preserved Apple
  additions, normal prior denied publication approval and hosted
  SDK artifact needed. Independent input/AVSpeech and native drain
  unestablished. No bypass or local build.
- Linux0fa11c37/ed55e84b six-case source correction; W3 test-only
  expect and exact receipt correction pending. Historical sixth
  overlay vulnerable lock evidence-only. Rebase exact isolated
  source/lock/receipt on patched common, preserve bounded native
  dependency provenance, original content fence and charge. Normal
  execution approval only after independent W3/W2 review; no runner
  changes/bypass, general X11 or Wayland activation.
- W3-TEXT ordinary/review stable, typed C0/IME excluded; W3-APP
  patched Edge support and later private BlindBase slot. Stock
  notification unresolved; denied private proposal review-only.
- W5 verify exact audit fix, common qualification and patched
  platform artifacts, 52 source-specific gates; no pass transfer.

Issue updates:
#2 https://github.com/AllAloud/allaloud/issues/2#issuecomment-7485199639
#3 https://github.com/AllAloud/allaloud/issues/3#issuecomment-7485202069
#4 https://github.com/AllAloud/allaloud/issues/4#issuecomment-7485204226
#5 https://github.com/AllAloud/allaloud/issues/5#issuecomment-7485206531

Disk5.7GiB at recovery, preserve5GiB floor; no heavy local builds.
No founder executable execution, installation, activation, main
merge, release, policy bypass, budget/audit/oracle relaxation.
First completion-only slot after exact patched artifact and native
preflight. Assignments posted, execution not verified. Product HOLD.

## D0 coordinated delivery checkpoint — twelfth coordination (2026-12-07)

Binding directives: https://github.com/AllAloud/allaloud/issues/6#issuecomment-7490953817

Eleventh 06ed16672df4b7aa38647104d86d76d5b82e5968 exact CI47842244996
eight enabled PASS (stress included, soak skipped), OpenSpec47842260678
PASS. W5 ad8971d7/W2 43443ff4 independently verified package-only
serde_json security remediation, exact patched lock
cba6a445eacd366e3a7139f7c1479c89168398c51a985ab66f7b205e11ae5dc0.
Accepted common for isolated native work, not product activation.

Native text47842275225 separate ARM64 failure retained: x64 64/64,
ARM64 50 pass/1 fail/13 not reached, missing readonly snapshot and
actual foreground displacement. Cause not established as dependency
regression. Test-only dca81f36 adds two actual focus transition gates
and foreground checkpoint refusal, no deadline/runtime/lock change.
Native47880382300 both arch PASS, OpenSpec47880396492 PASS,
CI47880389477 pending Windows at inspection. Scoped follow-up accepted,
no common merge until exact component CI and independent per-case review.

D0 independently downloaded secure edb71404/47879841560 both archives:
ARM64 16088367581, 5924618 bytes,
SHA256 9a40e4755f6f86e8fb3144277b42c632ed86e30c638ccf8947f461ae5ac0b4e2,
exe49126613e6e0a423840dfc51b7d18fd227478ce7295e6862969039f3c7387fb6;
x64 16086319267, 6236236 bytes,
SHA256 f035ab9c234487208f9b069975cd8ff78e353ead3b0e13ba998da8d66d0e3fe2,
exe95139209944aec18f82793549a0ba6924419026e63767a1ad031e1558e55ad1d.
CRC, PE aa64/8664, source/common/lock and exe/runner hashes match.
Audit, actual Edge2/2 and PS5.1 benign wrapper7/7 each passed.
5000 paragraphs/10001 nodes/20002 pages, cache1235457 bytes,
total traversal243.920/171.999s ARM64/x64. Separate small handoff
bf48f698/47880159829 both PASS, acquisition1/writer Busy4.
No actual speech reader execution or acoustic proof.

D0 requires native pre-start finalization correction before founder
slot. Exact6295b663/47881805586 both arch PASS five original-worker
tests each. Bounded2s join/closed start channel and sticky failure,
pre-revoked no browser; not native drain proof. W2/W5 review exact
source/logs. W1-WINDOWS assigned final direct-child06ed1667 artifact
with accepted platform+startup correction, exact lock/audit/native
Edge/wrapper/startup gates and new sealed bytes. No reuse of old
exe, no common pin churn for test-only harness, no hosted endpoint
retry. Current secure artifacts build-only HOLD guest use.
First completion-only D0 slot after final exact artifact and actual
endpoint/console/independent stop preflight; no founder builds/install/
settings/elevation, no concurrent access, x64 native separate.

Linux a93f446a/c48518cb exact patched overlay f7584419,
extracted a7e1847b4e731885ff74b8880974d7c11473e1367b2ddb1e9a2e2b8803314283,
receipt bcdf6364291113083c7e6a4ee1a2f5e63afbf5aae16697b720ca71899c6e9d39,
lock b4db7cd8cac8b59b2e110961b08a740d60bdf4481ec2035ff902552a41f7204f.
Matches W3 prior independent lock derivation; final six-case source
and receipt require independent W3/W2 review and normal explicit
operator authorization for exact compile/audit/supervisor selectors.
No historical runner change or bypass. General X11/Wayland excluded.
Mac81075d5a local44ed4ac6 patched source-only lock
0aa8e2babe91fe4cf23fa148358131477c84fc9f3c7213135db350c26f7e17b4;
280 common+10 Apple entries; no exact platform native audit/build.
Prior denied publication still requires normal authorization, no
alternate transfer/retry/local compile. Native input/AVSpeech open.
Stock notification independent P0, private proposal review-only,
typed C0/IME excluded; BlindBase later private slot.
W5 verify exact native evidence and all 52 gates. Disk8.5GiB, 5GiB
floor, heavy builds hosted. No main merge/activation/release,
policy/audit/oracle relaxation. Assignments posted, execution
not yet verified. Product HOLD.

## D0 coordinated delivery checkpoint — thirteenth coordination (2026-12-07)

Binding directions: https://github.com/AllAloud/allaloud/issues/6#issuecomment-7491291578
Material failed-gate update: https://github.com/AllAloud/allaloud/issues/6#issuecomment-7491322351

Accepted exact qualification-harness successor dca81f36002b7579de9a2e971b8c6e2541f76125,
published on integration/review-developer-preview-12 at the already
qualified SHA. Direct parent06ed1667; only live-smoke.ps1 and
qualification-plan.json changed. Runtime, lock and workflows identical.
CI47880389477 seven enabled PASS, OpenSpec47880396492 PASS,
native47880382300 both66/66=132 PASS. W5 33d5a9af independently
verified 88 diagnostic hashes,54 actual RichEdit snapshots and exact
focus transitions/edit delivery. Prior ARM64 readonly failure
47842275225 preserved. No mandatory runtime repin or duplicate CI.

Final Windows1e693f8643b11be62dc82538fbdd44097bb24187 direct parent
06ed1667, source acceptance W1-HOST/W2/W3/W5; exact47884188638
audit PASS, native builds completed. ARM64 job146857048559 FAIL
actual Edge large traversal; x64 still running at inspection.
D0 independently verified failure evidence16086684983,1940 bytes,
SHA256 f2555d5510c893aa23b2ba4e197666210b21bc2a3e19bb4bba04b3543951fd65.
Startup5/5 PASS (2.01s), log hash
e86e57993623364b7fff46ecf7a437b7dfd0d971009327ff886a58db8db25d86.
Edge log hash591f2ba5d01813d4b132eb0a3f43b27102cbea636f448a8310650a2745c629ab:
small root3 (22 samples) PASS, large complete root5000 (7 samples,
first1085), then acknowledged.rs:1383 Err(EventSource("Stale")),
1 passed/1 failed,18.82s. Distinct from prior partial-root failure.
No final ARM64 sealed artifact. W1-WINDOWS/W3-WEB/W1-HOST/W2
assigned precise original authority/epoch/lease/credit diagnosis
and content-free stage diagnostics if necessary. No guessed root
cause, retry-only, weaker fence, deadline or budget increase.
W5 preserve failed gate; verify x64 separately. Superseded binaries
must not execute on founder guest.

D0 actual read-only current-user guest readiness rechecked:
native ARM64 OS/process, interactive session, PS5.1.26100.9974,
installed Edge actual PE aa64, VCRUNTIME140 present, SAPI3 voices/
1 output/default available, PnP present AudioEndpoint1/OK1.
PnP status/token inventory not independent default MMDevice/
selected ISpAudio proof. Earlier benign owned stop4ms retained;
actual console Ctrl+C and original live reader stop required.
No browser/reader launch, binary transfer, install or configuration.
Completion-only first after exact accepted artifact and preflight.

Linux W3 final source review7491138932 and W2 health/release
review7491145807 accepted by D0: f7584419/c48518cb/a93f446a
six-case exact patched source-only proposal. Seven overlay hashes,
91 serde_json files, original provenance, isolated lock
b4db7cd8cac8b59b2e110961b08a740d60bdf4481ec2035ff902552a41f7204f
independently verified. No more speculative source work required.
Normal execution-policy/operator approval of exact audit/compile
and six original supervisor selectors remains required. No historical
runner edits/bypass. Native input/selected output/backend drain
remain separate, X11 general/Wayland unsupported.
Mac44ed4ac6 patched source-only, normal prior publication approval
and hosted Apple SDK artifact remain blocked, no alternative transfer
or founder build. W5 all52 gates retained; actual BlindBase subsequent
private slot, stock notification still unresolved, typed C0/IME off.
Disk7.1GiB, 5GiB floor, hosted builds only. Product HOLD; no main
merge, activation, release, policy/oracle relaxation or purchases.

## D0 coordinated delivery checkpoint — fourteenth coordination (2026-12-07)

Binding directions: https://github.com/AllAloud/allaloud/issues/6#issuecomment-7491967712

Final1e693f86/47884188638 audit and x64 PASS, ARM64 FAIL.
D0 independently verified x64 seven-member artifact16088623167,
6233646 bytes SHA256133b857a1192cbd7bd439cf8f518931a75b2fb746a971d88e94bd53aad47fa77,
native PE8664, exe16686592 SHA256
068ae8caff1c0028fc10b5db6ad1c3ae22ad8343f1d2d87200c4766feb7e4aa2,
exact common/source/fixed lock and startup/browser/wrapper receipts.
Startup5/5, Edge2/2, wrapper7/7, full5000 paragraphs/10001 nodes/
20002 pages/peak1235457 bytes, traversal110.141s. W2 independent
verification agrees. Scoped build/document/wrapper acceptance only;
no native speech, native product, ARM emulation or release.

Diagnostic f1201726ad108d21ab2ab3a7efe6abab966f7d82 exact47887685972
all3 jobs PASS including audit. D0 independently verified both
diagnostic archives, CRC, logs and actual per-case results:
ARM64 16090308252 3100 bytes SHA256
7f0165988ff71c410fd1c44c44f97a9ad0fc43c5cef3b5713bdf467621b193ff;
x64 16090557359 3098 bytes SHA256
c9401b53496c9ae1b91e1e15d54dee856819a267ba7154ee14aa66281117e71d.
Startup5/5 and Edge2/2 each; complete root5000, exact10001 nodes/
5001 fields/4800045 bytes/5000 windows/20002 pages/peak1235457.
Traversal228.499s ARM64,146.357s x64. No refusal reproduced.
Original1e693f86 ARM64 Stale failure preserved; cause UNKNOWN.
Diagnostic source changes only two native fixture files and workflow;
shared runtime/core, host_preview, lock unchanged. First-negative and
explicit post-failure snapshot distinguish authority observations;
no new native call for diagnostics, no lease or budget change.
Accept diagnostic evidence, not causal correction. No sealed ARM64
artifact from diagnostic run.

D0 separates private bounded native speech experiment from full
large-document product reliability. W1-WINDOWS to seal exact
diagnostic+startup+Edge+PS5.1+audit successor against06ed1667.
Preserve full large gate and all failures. If large gate fails,
prepare separate explicitly labeled private three-paragraph
completion-only experimental bundle, requiring exact small original
acquisition/refetch, startup5, wrapper7, fresh audit, fixed synthetic
fixture, original authority/fail-closed/stop, no ordinary interception.
Not substitute or pass for full large gate; never a release package.
Only D0 approves actual slot after W2/W5 exact source/bytes/safety,
actual active route, original console Ctrl+C, independent live owned
handle, incumbent recovery. No superseded artifact, local build,
install, config change, or ordinary reader activation. Controlled
diagnostic negative/refusal tests and genuine cause investigation
continue independently; no replay/rebind/expired renewal, larger
deadlines/budgets or repeated full matrices just for green.

Mac44ed4ac6 normal publication approval unavailable per exact
owner7491489948; Apple SDK native audit/build/fixture blocked.
Linux f7584419 accepted source, exact isolated audit/compile/six
supervisor selectors require normal execution authorization.
Owners identify normal approval surface or explicit unavailability;
no more speculative code, prior denied action retry, alternate
transfer, runner edits or bypass. Native x64 interactive host
separate. Notification and real BlindBase gates remain open.
Common06ed1667 and exact test-only dca81f36 unchanged.
Disk6.9GiB, 5GiB hard floor, no heavy local build. No founder
access or executable transfer this round. Product HOLD, no main
merge, activation, release or policy/oracle relaxation.

## D0 coordinated delivery checkpoint — fifteenth coordination (2026-12-07)

Binding directions: https://github.com/AllAloud/allaloud/issues/6#issuecomment-7492897356

Exact41e4e6bb8212d2099314505551d050efb83813a7 / 47892240555:
audit PASS, ARM64 PASS, x64 FAIL. D0 independently verified the
actual seven-member ARM seal16094120583, 5925655 bytes SHA256
931e697f4b14e7d133e4b18fb2105d2609ad12c4b115d6ed51f6b2321067eab2,
native PE aa64, exe14685696 SHA256
86e0ebc27fe84b5832af33724f32600d1107a75d8f367c45d7b80f0859f591c4,
common06ed1667/fixed lock, exact manifest and receipt hashes:
runner4f85ceb2cc7377837988d7d9e5116edaee8f15284377b6e65c2f860e367609c8,
startuped87a40f2c534a7359e6d399f54f3bf2389b11c0c84b3440e00ce60d499503b3,
Edge5a00b62d0a7bacf98a6880c0ef35860b623e232673b7073c752dc7d65ff2da9c,
wrapper6296b5133db155f6d88e0d85b26e2ec473105fffdce1aba3e30cc80a07f5353e.
Startup5/5, Edge2/2, full5000 paragraphs/10001 nodes/20002 pages,
peak1235457 bytes, traversal246.315s, benign PS5.1 wrapper7/7.
Accepted exact ARM build/document/wrapper scope; W2/W5 independent
final byte review pending. First completion-only experiment uses
this exact artifact after safety preflight, no separate small build
needed, no whole product/large reliability pass transfer.

Actual x64 failure16091333964 SHA256
8a9f99e840a64643fd8e3b2a10876d5b6262c17fc3e419333ad2da29be04e249:
startup5/5 and small PASS, full root5000; first original-ticket
negative at pages1415/nodes709/fields355, sink closed, epoch differs,
post-failure lease absent, since renewal459751us; native prepare
Stale at459961us, suite1/1 fail42.78s. Original authority retirement
observed, initiating invalidation unknown. Earlier ARM bare Stale
not proven same cause. W1-WINDOWS/HOST/W3-WEB/W2 investigate first
invalidation/terminal cause, preserve all evidence, no late revival,
larger deadlines/budgets, blind retry or speculative shared change.

Controlled381c0d81/47892962394 both4/4 PASS, verified actual
archives16094051016/16092417267. Cancelled credit, cancelled origin,
expired lease, held writer Busy distinct, zero pages/native owner
drained/ledger baseline/no replay. W3 fd8baf66/47892917806 ARM1/1
actual acquire-entry expiry, archive16093381466 verified;250627us,
untouched destination, native owner/cache/ingress baseline. Controlled
expiry/writer leave sink open/epoch matching, unlike actual x64.
Nine scoped assertions accepted, not historical causal correction.

D0 staged exact ARM archive in new private mode0700 temporary Mac
directory through existing authenticated GitHub CLI; SHA256/ZIP
verified locally again. No extraction, guest transfer or reader
execution, no credential export or auth change. Private path withheld.
Guest running. Actual benign Parallels advanced-terminal preflight
fixed finite loopback ping20; Remote Commander accepted Ctrl+C input
but all20 pings completed, exit0 after20.05s, no guest Ctrl+C receipt.
Remote cooperative-stop reachability FAIL. Prior owned benign live
handle termination4ms remains limited scope. No actual reader run.
W1-WINDOWS/W5 assigned verified dedicated native console/control
preflight and independent owned live handle observer, normal approved
tools, benign fixture, hosted helper only if necessary. No generic
process targeting, global key injection, local compile or config
changes. If unavailable, actual operator must be present at dedicated
console for benign Ctrl+C confirmation and first test. Selected
MMDevice/ISpAudio and physical acoustic/coexistence separate.
W2/W5 final exact ARM review before D0 completion-only slot.

Mac/Linux external operator approvals remain outstanding. No denied
operation bypass or more speculative source work. Common06ed1667 and
dca81f36 unchanged; native x64 separate, stock notification, actual
BlindBase/settings/coexistence still open. Disk6.8GiB, floor5GiB.
No main merge, activation, public release. Product HOLD.

## Founder testing authorization amendment — 2026-12-07

The founder explicitly authorizes the platform agents themselves to
use the Apple Silicon Mac and Windows 11 ARM64 Parallels guest for
actual testing via Remote Desktop Commander. This supersedes earlier
D0-only access restrictions; D0 retains slot coordination and exact
acceptance. W1-WINDOWS/W5 own first Windows stop preflight and, once
qualified, exact reviewed41e4e6bb completion-only speech execution.
W2 may participate by arrangement. W1-MAC/W5 own separate native Mac
test slot when an authorized exact built artifact is available.
W3-APP may use later slot for actual synthetic BlindBase tasks.
Exclusive foreground/input/audio ownership; no interference with
incumbent or personal data. Private synthetic workspaces, verified
hashes, independent emergency stop, restoration and evidence required.
No need for D0 personally to execute every test. No permission for
local development/build outside existing constraints, installs,
elevation, configuration changes, denied-action bypass, production
activation, main merge or release. Actual remote Ctrl+C preflight
failure remains binding; confirm genuine cooperative stop before
reader execution. Native x64 and Linux operator gates separate.
Binding amendment:
https://github.com/AllAloud/allaloud/issues/6#issuecomment-7493776065

## Active staffing consolidation — 2026-12-07

Five active roles: D0, W1-WINDOWS, W1-MAC (also Linux), W2 (all shared product), W5 (independent qualification/application lab). Former standalone lanes transfer ownership after final handoff and pause. Preserve branches and evidence. See developer-preview-delivery-team.md; binding issue #6 comment7494700493. Supersedes historical staffing only, all gates remain.

## Consolidated delivery review — 2026-12-08

Binding directions: https://github.com/AllAloud/allaloud/issues/6#issuecomment-7497855394

W3-WEB/HOST/TEXT final handoffs accepted (7497224234/7497229372/
7497230952). Shared accepted06ed1667/dca81f36 unchanged, no separate
unmerged shared adoption. Preserve all old branches/worktrees.
Linux/application final handoffs not independently located in current
receipts; W1-MAC/W5 recover existing evidence. Five active roles remain.

Windows e5c81156784026418b263c5252c02ca2037cd8a5 / 47928558666
all3 jobs PASS incl audit. D0 independently verified native receipt
archives and CRC: x64 16109047038 2411B SHA256
0f6bc94bd5e3ec61e9d16903bc26f855dfd2d3206033c4ce9b28a1b47e68c74d,
ARM64 16108617861 2407B SHA256
a25c131fc5abe179f88a46adde4e453d37d16289192c272f45c35a6e1fd777ab.
Native3/3 each: distinct exact installed token, real default,
native rate/volume readback, invalid/alias refusal, unchanged system
default, no speech. Accept scoped component. Tagged selected_profile
is still unadopted seam; native tests exercise underlying Sapi5Engine
helpers, not actual tagged route lifecycle. No DP07/08 product pass.
Next joint W1-WINDOWS/W2 integrated actual selected profile and
idle controls/retirement/drain/negative config/stop evidence.
Preserve exact41e4e6bb ARM speech experiment independently of this
product delta. Dedicated console operator and independent stop still
needed; no old-binary replacement or repeated failed remote Ctrl+C.

Shared19e9003a source review: numeric range validation, UI rejection
and prior draft preservation, lower-layer/sibling semantics, validated
last-good per-file recovery and original corrupt-byte preservation.
Exact lock unchanged. Provisional component review, integration HOLD:
OpenSpec47929913873 passed; prior ef8e32e8 CI47928614341 overall fail
(macOS portable cancelled, seven other enabled pass); final
47929908242 Windows147020911068 fails No unwrap, expect or panicking
macros; rest pending at inspection, exact log unavailable until
run completes. W2 diagnose/fix real gate without relaxation.
Further required: accessible distinct apply/save/backup/recovery
outcomes, restart/I/O failure tests and original profile recovery;
save currently void/log-only, primary may commit while backup fails,
no all-or-nothing promise. preserve_unreadable_layer may leave
partial exclusive sibling on write/sync failure; never accept as
complete preserved original. No broad store rewrite. Dry merge-tree
19e9003a+e5c81156 conflict-free; not merged. Joint integrated candidate
after corrected shared qualification; W5 independent native effect.

W5 current published qualification33d5a9af unchanged; no new final
report located. Recover private application handoff, CFG01/02/03
native keyboard, actual settings effect/restart/rollback, stop/acoustic
and BlindBase evidence. W1-MAC published81075d5a and Linux a93f446a
unchanged; normal publication/authorized native execution blockers
persist in available evidence. Request actionable operator path, no
reassignment bypass, local compile or speculative source-only work.
x64 first-fault diagnostic b01f8a70 green without cause. No blind
reruns. Disk8.5GiB, 5GiB floor. Product HOLD, no main merge,
activation or release. No founder access this round.

## Consolidated second milestone review — 2026-12-08

Binding directions: https://github.com/AllAloud/allaloud/issues/6#issuecomment-7499615398

ACCEPT exact shared a4290402b45b3da9c6ad1370c218c0db5163b730,
published as integration/review-developer-preview-13. Exact
47936499139 all eight enabled jobs PASS (soak skipped),
OpenSpec47936504140 PASS. Prior Windows neutral_platform_cfg failure
preserved. Actual lock diff exactly one okur-runtime dependency edge
to already locked tempfile3.27.0, same package/version/checksum.
D0 accepts edge and exact audit. Shared portable settings/recovery
receipts, complete synced original preservation before noclobber,
actual primary/backup failure distinctions, latest generation and
idle announcement accepted. Native applied voice, visual/muted result,
all-file atomicity and full settings acceptance not established.

ACCEPT Windows26c0f4ef364105c66c22889d7be1fc3effd884f0 scoped
prepared owner, exact47935526674 audit and both native jobs PASS.
D0 independently verified archives and CRC:
ARM6416111752134 1548B SHA256
f6d5d23802b44963714c6b17cd5aa71efe8d8fe89707f0c3fa19a4845505bd6b;
x6416111073867 1543B SHA256
c566f47d58580fafce81097f5bea5cc7f37bc0cf5e2954b2e1e7b7759a51c01b.
Actual2/2 each, private unprobed bound route refused claim,
native idle controls/readback, invalid unchanged, original disposal
before replacement, native write then injected verification failure
sticky/no retry/disposal. No actual active speech/selected endpoint
or spontaneous native fault evidence. Proven-route finish checks
native DONE/last stream/event queue/no operation; active drain open.
Dry merge-tree a4290402+26c0f4ef clean51f4b239, not integrated.
Historical platform workflow old common pin retained as evidence.

Next joint integrated product milestone: W2 shared typed apply
transaction, W1-WINDOWS native owner/route; actual settings keyboard
edit -> pending validated profile -> original route retirement and
independent drain -> verified new exact native profile and route ->
actual applied receipt -> persistence of that revision -> distinct
save/backup/recovery outcomes -> restart. Invalid requests do not
invoke or falsely persist; Busy/Stale preserve original authority;
uncertain native failure disarms, recoverable prior profile retained,
no fallback/replay/stale revival. Accessible status even when
muted/unavailable, no forced speech interruption. W5 independent
CFG01/02/03, actual native effect/restart/rollback, full relevant
qualification. Use new shared pin and exact new audit for successor.
No additional isolated metadata milestones as substitutes.

Exact secure ARM41e4e6bb existing completion-only experiment
remains separate and available, no rebuild necessary. Dedicated
console operator, benign cooperative Ctrl+C early return, independent
live handle and actual selected endpoint, acoustic witness required.
Remote bridge previously failed. W1/W5 coordinate user-assisted slot,
continue eligible work if absent. No reader execution this round.
W5 published qualification33d5a9af unchanged at review, no new
independent final report found. Full DP gates remain open.

W1-MAC83ac403f documents owner-run audit of exact44ed4ac6 290
dependencies with pinned cargo-audit0.23.0, DB b5747e8b, exit0.
Accept reported advisory-only scope, not D0 independent rerun or
registry/yank check; three unmaintained warnings. Linux source
a93f446a/f7584419 recovered. Normal publication/native execution
approval unavailable; no build/native fixture. Ask precise normal
operator step or pause blocked work, no reassignment bypass or
founder build. Disk7.5GiB, hard5GiB floor. No main merge,
activation or release. Product HOLD.

## Consolidated third milestone review — 2026-12-08

Binding directions: https://github.com/AllAloud/allaloud/issues/6#issuecomment-7500520515

Shared df435ef3b713c52c3cca0a275da0123131652fdd source review:
typed selected-profile request/result and original route retirement,
guarded manager binding, fresh health, conditional persistence,
accessible status implemented. CI47949130982 FAIL, five of eight
enabled jobs passed (format, RustSec, stress, two experimental
workspaces); soak skipped. Exact Windows147082269882,
Linux147082269416, macOS147082269945 each core834 pass/3 ignored,
catalog5 pass/2 fail. Independently inspected logs: four internal
"voice" literals at engine/selected_profile.rs22,23,27,31 and
unused selected-profile-busy catalog entry. Main suites did not
reach later new runtime transaction tests. OpenSpec47949135357 PASS,
lock unchanged. No adoption; accepted shared a4290402 remains.
W2 correct catalog without gate relaxation, distinguish Busy/no
submitted revision from actual pending, targeted catalog and both
new runtime tests then full hosted CI. Check initial unsupported
voice fields, exact receipt/current manager/route, accessible
failure status and friendly names tied to exact IDs.

Windows9db9f3e32cd9a9465516ab9ec720ac3432cc7b74 reconciled
direct child a4290402, lock identical, ordinary workflows unchanged,
historical isolated workflow receipts retained on original refs.
Reconciliation only, no combined CI or product qualification.
Dry merge-tree df435ef3+9db9f3e3 conflict-free71b01910, not merged.
W1-WINDOWS implement actual native adapter in exclusive files
concurrently with W2 correction; then one exact integrated
candidate, fresh CI/audit, native qualification and W5 actual
keyboard settings/apply/persist/restart/negative and active old
owner drain. No further isolated metadata substitutes. No new
runtime pin until qualified exact candidate.

W5 published33d5a9af unchanged, no new independent report found.
Assigned independent controlled UI and real file receipt checks
as soon as corrected shared candidate available, actual app
fixtures and integrated native settings/restart/rollback/BlindBase.
Existing ARM41e4e6bb completion-only experiment unaffected.
Real dedicated console operator, independent live handle, selected
route and acoustic witness still required; prior remote Ctrl+C
failed. W1/W5 coordinate user-assisted slot; no new build needed.
No founder access this round.

Mac/Linux platform requirements7499739417 reviewed, design only:
AVSpeech original utterance property/identity readback not cached
settings; SSIP exact same-session supported profile or refusal,
currently default-only. Original local Mac44ed4ac6 normal
publication/Apple SDK build/fixture approval unavailable. Linux
a93f446a OPERATOR-QUALIFICATION.md exact f7584419 overlay/lock/audit/
compile/six private selectors approval unavailable. D0 re-read
original request; no authorized action established. Pause genuinely
blocked work, no denial bypass, founder compile or speculative
repin. Disk7.9GiB, hard5GiB floor. Product HOLD; no main merge,
activation or release.

## Consolidated fourth milestone review — 2026-12-08

Binding directions: https://github.com/AllAloud/allaloud/issues/6#issuecomment-7509110770

W2 f75296a8a659353b1a9ee44b47e40bbc5853d405 scoped targeted
acceptance. D0 retrieved exact job147100262915 log (43372 bytes),
47954322510 PASS: catalog7/7, core3/3, runtime4/4 including actual
controlled UI/real TOML, lost manager, revoked route receipt and
renewed health cannot revive original receipt. Friendly names/exact
IDs, Busy vs pending and initial unsupported options corrected.
No native proof. D0 actually dispatched full CI48007541980
(command stress enabled) and OpenSpec48007711075 at exact f75296a8.
No duplicate run; accepted common a4290402 remains until full pass.

Windows b2a13c154f2d805e8fd9fcd69a22f254efb96125 draft native
owner/worker delta from cbde78c6 (021e4129+b2a13c15):
five files951 insertions/27 deletions. D0 reviewed actual source:
original MTA, retire/finish, sole construction, actual profile
readback, bind, fresh health and bounded join; not compiled.
Dry merge-tree f75296a8+b2a13c15 clean6380dee8, not merged.
Settings-only startup is missing shared contract; fixed foreground
document cannot legitimately open settings. Draft UiInput token
holder is not native TypedFocus evidence.

Workload rebalanced, five roles retained. W2 owns explicit bounded
settings-only no-global-hook startup through existing shared host
and real Settings Center, no reader/document commands or pretend
typed-focus, Full speech guard before any audible probe and
throughout scope, exact cut route retention, accessible independent
status and close/stop. Preserve ordinary input gates. W1-WINDOWS
owns native worker/adapter, actual compile and exact retirement,
startup failure/drain, no duplicate shared API/build orchestration.
One integrated candidate after shared qualification. Settings-only
scope not full reader or active speech qualification.

W1-MAC temporarily assigned authorized hosted build/reproducible
packaging for exact integrated Windows private settings executable,
separate workflow/packaging files and branch, plus focused native
startup/retirement review. Coordinate final SHA; no duplicate full
CI, no native/shared source edits, no historical workflow changes,
no Mac/Linux denied-action bypass. Resume native platform work
when normal approval exists. W5 owns independent actual keyboard/
settings/persistence/restart/rollback/app qualification, not build
packaging. Published W5 33d5a9af unchanged; no new independent
report located. Existing ARM41e4e6bb experiment separate, actual
console operator and independent stop/route/acoustic witness still
required; no unqualified execution. No device access this round.
Root6.3GiB, 5GiB hard floor, hosted heavy builds only.
Product HOLD, no main merge, activation or release.
