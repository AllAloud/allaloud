# W2 native adapter checkpoint — D0 review requested

Date: 2026-12-05 UTC / 2026-12-06 Israel.
Baseline: 5575fab4de65464d0c393ae6d1d2ac6b837b1c58.
Implementation candidate: b43586862675744e6aa8a23c8714717a18fda844.
Branch: openspec/implement-origin-fenced-output.

This is the early reviewable interface, not acceptance of the entire change.
No main merge, platform activation, native synthesis backend replacement,
reference update or legacy replay change is included.

## Contract and proposed shared seam changes

- Use okur_runtime::speech::output_port. Native host supplies FocusOutput
  to the existing SharedFocusOutput seam and retrieves the attached port
  through OutputConnection. Exactly one port per CommandAdmission.
  No second command engine or independently fabricated origin.
- Command origins retain the original W1 command, scope, generation,
  activation and expiry; scalar focus additionally records the independent
  role/name source and capability statuses. Unknown facts are not invented.
- ObservationCapture is obtained before acquisition with source/sequence;
  AdmittedObservation is an opaque, single-use receipt from the existing C1
  receiver. Both pre-acquisition captures are required for an attested
  pair. The native adapter must not construct or refresh a receipt.
  D0 must review the bounded carriage of those captures through the live
  ingress and existing reducer; currently only the receipt seam and
  synthetic end-to-end fixture exist, not live event-path migration.
- Proposed W1 changes: exclusive output owner, shared compare-and-advance
  monotonic epoch, independent cancel waker, health deadline publication and
  eligibility validation, original authority checks at publication and
  dispatch, and C1 lifecycle/sleep/stop cancellation notifications.
  These are candidates for D0 review, not unilateral changes to frozen APIs.
- Submit reserves count/bytes invisibly under a bounded exclusive ledger,
  then checks the original authority with monotonic epoch/generation,
  document, original deadline, route and protection checks before making
  the reservation visible. The epoch read is the logical fence when
  subsequent checks succeed. No native API runs within the ledger.
- PreparedDispatch reserves one native slot but exposes no text. Call
  begin_native_call immediately before invoking the real backend; it
  rechecks original authority and transfers the payload and immutable tag.
  Native invocation after logical commitment is not physically atomic with
  stop; the independent native cancellation owner must handle that race.
- Keep the exact tag (session, output ID, epoch, backend/settings revisions)
  with the native handle/callback context. Do not retry an uncertain effect
  or assign old callbacks to new output. A terminal acknowledgment means
  that retained native resources are released, not merely that stop was
  requested. Preserve the prepared/native inventory on Busy; retry ledger
  bookkeeping, never the native effect. A stale terminal can retire only
  its own inventory. Any continuation requires a fresh fenced submission
  using the original authority.
- Health starts Unknown. Obtain a ticket before independently probing the
  selected usable feedback route. Report the actual observed time or
  Unknown/Muted/Unavailable. A configured voice or queue acceptance is
  not health proof. W1 must cap its immutable eligibility deadline to the
  actual lease; W1 checks the published bound. Use an independent monitor
  timer for expire_health, and do not recover from stale probe results.
- Register both work and independent cancellation wakers, then recheck
  state to avoid lost wakes. Wakers must notify only, not synchronously
  execute native APIs or reenter the ledger. On epoch mismatch request
  native stop independent of semantic engine and output queue. Do not
  count stop request as acoustic silence. On backend loss invalidate
  authority; route/settings revisions must monotonically advance on
  replacement. Reacquire actual health before W1 preparation.
- Provisional limits: 64 outstanding entries, 256 KiB accounted live-entry
  charge (structural size + conservative overhead + retained text), 16 KiB
  single text, one in-flight native utterance, 250 ms health lease.
  Fixed vector capacity and bounded scalar focus rendering are additional
  storage; native-owned copies and buffers require platform-specific
  accounting. Priority classes use FIFO within class; full arbitration,
  interrupt policy, history, Say All and independent Braille lanes are
  not yet migrated. No network/AI dependency.

## Native agent integration instructions (review candidate)

Compile-checked common example:
crates/okur-runtime/examples/shared_output_adapter.rs.

Windows: map SAPI/OneCore backend-specific utterance IDs and callbacks to
the original OutputTag, independent stop and route monitor. Preserve voice
selection and fallback behavior. macOS: preserve utterance identity across
native speech delegate callbacks and cancel independently of accessibility
reduction. Linux: preserve native speech service message identity and
monitor actual connection/route health independently of AT-SPI work.
All platforms must report supported vs unavailable callback capabilities,
not synthesize a Started/Completed event from submission. None of these
platform mappings is implemented or acoustically qualified here.

## LAB-P02 coordination request — W1-WINDOWS

Use the C1 owner-attested pair for same-action duplicate observations
only after positive correlation. Two independent actions with identical
spoken text must retain two original observation identities and produce
two tagged outputs. Do not infer pairing from equality, proximity, or
provider-local causal IDs alone. W2 now has synthetic actual C1 receiver
tests for both cases; Windows owner should run the real BlindBase
notification reproducer and report capture identities, C1 admission/pair
disposition, W2 output IDs, native submission and physical audio separately.
No real Windows result or owner acknowledgment is asserted.

## Verification, blockers and rollback

See the dated evidence entry below. D0 review of the proposed C1/W1 seam
changes and native ownership contract is required before integration.
Host legacy presentation can still bypass W2; the complete publication gap
is not closed until all applicable live paths are migrated. Direct document
epoch and some fault paths reject stale commitment but still require audit
of independent native cancellation notification. No physical latency,
stop, recovery, protected-content or device/voice failover gate is qualified.
Full workspace/platform/parity and extended soak gates remain open.
Do not enable active interception or archive the OpenSpec change.

Rollback: before native integration revert the candidate and its evidence
commit on the integration branch; keep existing legacy adapters and corpus
unchanged. Do not reset other agents' branches. After integration,
coordinate rollback with D0 and all native owners before enabling any
affected route.

### Evidence — 2026-12-06 UTC

Executed on aiserver as debian, using the allocated worktree and retained
cache; CARGO_INCREMENTAL=0, CARGO_BUILD_JOBS=2, debug info disabled for
dev/test. No build or test ran on the founder's Mac. Candidate SHA above.

| Gate | Result |
| --- | --- |
| cargo fmt --all --check | PASS |
| cargo clippy -p okur-runtime --all-targets --all-features --offline -- -D warnings -D clippy::indexing_slicing -D clippy::string_slice | PASS, including adapter example |
| cargo test -p okur-runtime --lib --offline -- --test-threads=1 | 175 passed, 0 failed, 2 existing opt-in soaks ignored; 1.94 s test execution |
| openspec validate --all --strict | 29 passed, 0 failed |
| check-reference-separation.sh baseline..HEAD | PASS |
| git diff --check | PASS |
| target storage | 818 MiB including retained cache, below 3 GiB allocation |

New executable cases (8): invisible reservation vs stop, committed
then revoked before native dispatch, stale callback and health rejection,
independent equal-text notifications, positively attested same-action C1
pair, full lane vs emergency/document revocation, backend/protected
rejection, and real W1 focus command origin/health eligibility deadline.
All passed on the candidate. Existing W1 and C1 portable regression
tests passed in the same suite. Initial strict Clippy flagged redundant
large enum metadata; removed that copy and reran successfully.
No performance claim is inferred from total unit-suite duration.

### Second W2 checkpoint — 2026-12-06

Candidate: 30c6350aa2ab9d7a89e302723633cfe10a00cfb1 (on
994a685436c4a622996cf12ace111ea8e8d768af). D0 integration head at inspection:
4366c9f0. No D0 approval of the first shared-interface proposal was found in
the integration branch; this slice modifies W2 output_port.rs only.

- Health probes now carry a private port incarnation and monotonic probe
  ID. Cross-port results, replayed reports and older probes superseded by
  a newer accepted report are rejected. An expired previous usable lease
  causes a new output epoch even when recovery succeeds before the
  monitor's next expiry tick. Old dispatch cannot be retagged.
- Native tags include a private monotonic process-local port incarnation,
  preventing accidental callback collision even across separately created
  fixture sessions with the same nominal session ID.
- The hard 64-entry / 256 KiB accounted live-entry caps are unchanged.
  Reserve two slots and two maximum-sized charged utterances for each of
  Critical and Interactive. Other classes cannot consume the unused
  reserve; charges include prepared and native in-flight inventory.
  Urgent FIFO precedence remains, with an interactive FIFO turn after
  at most four consecutive urgent dispatch attempts when interactive
  output is pending. This is an admission/dispatch fairness rule, not
  a physical latency guarantee or a promise to present expired origins.
  Native preemption, independent active cancellation, and long utterance
  / continuation authority remain separate outstanding concerns.
- The reserve counts, burst limit and process-local incarnation are
  provisional W2 engineering decisions for D0 review. No new public
  constructor or C1/W1 seam changes; the opaque tag/ticket representation
  changed, so rebuild native adapter examples at the pinned revision.
- No changes to LAB-P02 correlation, native worktrees or legacy renderer.
  Prior same-action and independent repeat regression tests still pass.

Exact candidate checks (aiserver, debian, same lane-local cache and
CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=2 CARGO_PROFILE_DEV_DEBUG=0
CARGO_PROFILE_TEST_DEBUG=0):
- Strict runtime Clippy, all targets/all features, offline: PASS.
- Full runtime library suite: 179 passed, zero failed, two existing
  opt-in soaks ignored; 1.48 s test execution. Four new test functions:
  essential reserve count and byte saturation (both directions), bounded
  urgent burst, cross-port/reordered/replayed health and callbacks,
  expired lease recovery without timer poll. Existing full-lane emergency
  test now saturates both essential classes; all prior tests pass.
- Workspace format check, reference separation, git diff check: PASS.
- OpenSpec strict: 29 passed, zero failed.
- target: 818 MiB inclusive of retained cache. Root free at last build:
  approximately 9.9 GiB, above heavy-build minimum but below desired
  operational headroom. No full workspace or native builds attempted.
- Initial Clippy rejected deprecated fetch_update; replaced with the
  repository's existing try_update idiom and reverified.

D0 next dependency: review the original C1/W1 changes and bounded live
observation carriage, and ratify separate active playback lifetime versus
short original publication deadline, including how direct document/stop
revocation independently reaches the actual native cancellation owner.
Do not claim the 250 ms publication lease is a physical audio timeout.
No native acoustic, platform, full scheduler, or LAB-P02 closure.

### DOC-P01 — W2/W3 coordination proposal, 2026-12-06

Binding D0 contract:
4366c9f0c33423074961c8d6c831540131ab0634,
docs/allaloud/architecture/bounded-document-publication.md.
W2 portable test candidate: 8811ffca963e5ca75d3cc99e64c80637d7aea889.
W3-WEB branch at inspection: openspec/implement-bounded-document-publication,
4366c9f0. No new document representation or scheduler added. No changes to
C0/C1/W1 or host interfaces in this checkpoint.

Proposed integration requirements for D0 and W3 owners:

1. Carry the original document transfer key and revision/base revision
   through acquisition, build and install. W3 owns validation of the
   actual transfer and its continuation, not W2. A compatibility
   DocumentEpoch is only an additional monotonic fence, never evidence of
   native document identity. Do not create output origins from completed
   document chunks, new revision IDs, current focus or rendered strings.
2. Same-revision partial commits are coverage updates, not a new speech
   authorization. An explicit navigation request may publish only a
   separately validated original W1 command or C1 observation origin,
   with proof that its requested anchor/range belongs to the committed
   revision. A continuation must retain its original authority and never
   silently rebind to a newly installed revision. D0/W3 must review how
   the original revision-bound proof accompanies that request through
   the existing reducer; no new W2-side document cache or transfer IDs.
3. For a current revision replacement or retirement, revoke the original
   C1 generation/document authority before making the replacement
   available to the reducer, and independently advance the W2 epoch
   and notify the cancellation owner. Existing W2 commit and dispatch
   fences reject the old origin; native inventory remains charged until
   actual release. Old marks cannot authorize cursor movement. A late
   cancellation for a previously retired transfer must not revoke a
   newer current transfer. A cancelled unpublished staging transfer
   must not automatically invalidate unrelated valid committed coverage;
   W3/C1 determine which authority was retired.
4. Existing changed C1 context publication already advances document
   and W2 epochs in the W2 candidate. Direct DocumentEpoch::advance
   rejects stale submissions/dispatch/callbacks but does not itself
   signal native cancellation. Do not rely on it alone. Request D0 to
   serialize the authoritative document retirement notification through
   the existing C1 lifecycle control and W2 epoch/cancel wake mechanism.
   Review the order against concurrent native health recovery and C1
   resynchronization: no usable new input/output authority during a
   pending transition; no health report or successful document install
   may implicitly rearm. Reuse the same control lane, not a second
   cancellation queue. A native call already logically dispatched can
   race actual stop; physical stop remains a separate native gate.
5. W3-TEXT owns native offsets and Unicode-safe fragmented logical units.
   W2 consumes only validated logical output units, not raw chunks;
   do not fabricate whitespace or marks at chunk boundaries. The existing
   W2 utterance byte bound is not a document length limit. Large speech
   units need separately qualified revision-pinned continuation, preserving
   original authority and explicit unsupported/partial outcomes.

Evidence: three additional portable tests in W2 output_port.rs:
- Same-root revision change during invisible reservation: stale output
  rejected, no committed inventory, output health Unknown.
- Document generation replacement with prepared or attempted output:
  old epoch revoked, no dispatch/marks, charge retired only on terminal
  acknowledgment, no fresh output without new health and original origin.
- Direct compatibility epoch retirement with prepared or attempted
  output: stale admission/dispatch/marks rejected; existing independent
  interrupt works with the ledger held. This test explicitly invokes
  that interrupt, not proof of automatic C1 wiring or physical stop.

Full runtime library suite: 182 passed, zero failed, two existing opt-in
soaks ignored (1.47 s). Strict runtime Clippy all-targets/all-features,
workspace formatting, OpenSpec strict 29/29, reference separation and
diff checks passed. Local target 818 MiB, free root 9.6 GiB, aiserver only.
No W3 transfer implementation, native LargeDocument, Unicode acquisition,
physical audio, or end-to-end DOC-P01 qualification asserted. D0 must
review the overlapping integration requirements above and coordinate
with W3-WEB/W3-TEXT before changing shared interfaces.

### Bounded native progress manifest — 2026-12-06

Candidate acd51e445a829b789fd6804e403b3da6696637b2, following DOC-P01
coordination commit f74a426d. D0 integration head at inspection remained
4366c9f0. Only W2-owned output_port.rs and its adapter example changed.
No frozen C1/W1/host seam changes, no W3 document model changes.

- submit_marked admits an ordered manifest of at most 64 opaque nonzero
  marker IDs with strictly increasing byte offsets into the exact UTF-8
  rendered utterance. Offsets must lie within the payload at scalar
  boundaries; this is NOT native-offset conversion, grapheme segmentation,
  or document-anchor validation. Those obligations stay with W3-TEXT,
  W3-WEB and native adapter owners. Never invent semantic markers from
  byte offsets or synth submission. No speech permission follows from
  committing document chunks.
- Manifest storage is shared between the charged ledger entry and the
  native dispatch, not duplicated. Admission includes manifest size and
  reserves headroom for maximally marked essential utterances. The same
  64-entry / 256 KiB / 16 KiB caps and original-origin fence apply.
  Native owners separately account their own conversions/buffers and
  acknowledge terminal only after releasing retained resources.
- Callback markers must match the exact output tag and an admitted
  marker ID, be strictly advancing, occur after start while not paused,
  and pass the original authority fence. Unmarked utterances reject
  progress callbacks. A stale nonterminal callback has no semantic
  effect regardless of marker validity. Late terminal acknowledges only
  actual inventory release.
- Current callback disposition is NOT independently sufficient to mutate
  a cursor or dispatch continuation: the existing reducer must validate
  the original revision/anchor at its own final mutation boundary.
  No physical audible-progress guarantee from callback ordering.
- The existing example now includes marked admission; W3 owners and
  native adapter owners should coordinate marker-to-anchor mapping via
  D0 and retain the pinned original origin. The 64-mark limit is a
  provisional W2 decision, not a document limit. No automatic long-unit
  splitting, native SSML conversion, or active playback lifetime change.
  Direct document-epoch cancellation notification and live host
  observation carriage remain D0 integration dependencies.

Verified on aiserver with the existing lane-local cache:
strict runtime Clippy all-targets/all-features (including example),
workspace formatting, full runtime library tests (185 passed, 0 failed,
2 preexisting opt-in soaks ignored; 1.49s execution), OpenSpec strict
29/29, reference separation and diff check all PASS.
Three new test functions cover UTF-8 marker boundaries, duplicates and
ordering, unregistered/paused/late marks, oversized/unmarked manifests,
and 128 bounded saturation-and-drain cycles (>1000 marked submissions).
Stress includes ordinary/interactive/critical byte reserves, exact
charged-byte accounting, stop with native inventory retained, stale
progress rejection and terminal release. No native latency or acoustic
claims. Target 818 MiB; root free 9.0 GiB. No other worktrees modified.

### Prepared ownership and independent operation watchdog — 2026-12-06

Code candidate: 5335a694310a0f30b0d7a2e9dae103613a9198f4.
Previous checkpoint: 306d5256. D0 integration inspected through f06d8fc9.
No frozen C1/W1/host edits in this slice.

- PreparedDispatch now abandons its exact prepared slot on Drop using
  a single atomic ID and wake, without acquiring the ledger. On the
  next ledger operation the abandoned entry retires once. Busy retains
  the token for retry; after actual dispatch the prepared token is
  detached and its Drop cannot release native inventory. An explicit
  cancellation clears only the corresponding prepared ID. An old token
  cannot clear a replacement even with priority-reordered output IDs.
- The independent native_operation_lost watchdog checks the original
  port/session/epoch and exact attempted native owner. Its one compare-
  and-advance revokes current route availability without taking the
  scheduler lock. No retry into a newer epoch. A concurrent genuine
  terminal following the owner read may drain the failed operation;
  revocation in that race is intentionally conservative. A delayed
  report after retirement or replacement is rejected even in the same
  epoch. Success is a stop/recovery request, not a terminal event.
  Keep native inventory charged until independent release evidence.
- The adapter example covers tagged watchdog reporting and preparation
  abandonment. The platform must supply actual watchdog evidence and
  independent native stop; no actual native watchdog timer or backend
  replacement was implemented in this slice.

W3-WEB coordination update: D0 82742a78 clarifies that W3-TEXT is future,
not an active lane. W3-WEB owns the minimum document-specific offset,
fragment and continuation work. Reviewed W3 preliminary 167c0b33 and
handoff: transfer identity, page ordering, numeric/opaque ranges and
fragment coverage do not confer output authority. Preserve original
revision-scoped semantic anchor, explicit logical completeness and
native-range proof when mapping to W2 rendered markers. Never speak
transport fragments automatically. Existing W3 events/event_budget
diagnostics proposal is distinct from W2 cancellation seams; no edits
to those files here. D0 still must serialize overlapping changes and
approve the shared port. No new W2-side document representation.

Exact code candidate verification: strict runtime Clippy all targets and
features (including example), full runtime library tests 189 passed,
0 failed, 2 preexisting opt-in soaks ignored (2.33s test execution);
workspace fmt, OpenSpec strict 29/29, reference separation, diff check
passed. Four new tests cover dropped preparation while ledger is held,
old token Drop after replacement and after dispatch, tagged failure
while ledger is held with charge retained through recovery, and failure
of a retired same-epoch operation. Initial Rust edition syntax and
Clippy test guard lifetime errors corrected before clean verification.
All work on aiserver, target 818 MiB, root free approximately 8.5 GiB.
No native acoustic, long-playback lifetime, automatic document retirement
wake, live ingress migration, or full platform acceptance claimed.

### Opt-in native output history — 2026-12-06

Code candidate d1cffc24cc3e0e92fa9e88363ed5fdf75dcdaef3; previous
handoff d754acb7. D0 integration inspected through f06d8fc9.
Changed only W2 output_port.rs and the compile-checked adapter example.

- History defaults off. Explicit user opt-in and explicit trusted
  presentation-owner eligibility are both required; ordinary submission
  and marked submission do not record history. Never opt in the viewer,
  diagnostic narration, typing echo, or private fields.
- All nonordinary origins are rejected before payload copying at W2
  admission. The original commit/dispatch authority fences still apply.
  History is created only at the successful logical native dispatch
  boundary, not on queued publication. A cancelled/stale preparation
  has no history entry. No claimed acoustic delivery.
- Each item distinguishes logical Attempted, native Accepted/Started,
  Paused/Resumed, and terminal outcomes; separate accepted and started
  evidence survives terminal status. Stale terminal release is labelled.
  Stale nonterminal callbacks remain rejected, not inferred delivery.
- Bounded in-memory history: at most 32 items, 64 KiB charged history
  storage, 2048 UTF-8 bytes per item at a valid scalar boundary, explicit
  truncation label and oldest-first eviction. These are provisional
  separate W2 history budgets, not changes to the existing output
  queue limit. No disk/network/serialization or raw payload logging.
- Content-free summary snapshots contain tag, priority and stages, not
  text or semantic target. A selected item can be retrieved only via
  the explicit text accessor for an actual user selection; its wrapper
  intentionally lacks Debug/Display/Clone/serialization. No clipboard
  action, automatic export, UI or new speech permission. The caller
  must gate selected-text access on the user request and not log it.
- Clear and disable retire history generation and contents; pending
  submissions admitted before those operations cannot repopulate
  history, even after re-enable. Late callbacks only update an extant
  exact tag. Default-excluded viewer submission prevents recursion
  when the presentation owner uses the prescribed path.
- Ordinary classification is not proof that arbitrary user data are
  public. Opt-in history is private in-process text, not a redaction
  engine; no claim of arbitrary secret detection, secure allocator
  erasure, or recall of a selected-text copy already returned to the
  caller. Caller allocations and native buffer retention still require
  separate accounting. Production UI/settings, trusted presentation
  classification and viewer exclusion must be wired and independently
  tested before AC-AA-SPK-06/07 closure. Legacy SpeechThread history and
  speech-log behavior remain unchanged for historical parity; they
  cannot be used to assert W2 privacy or acoustic acceptance.

Exact candidate checks: strict runtime Clippy all targets/all features,
full runtime lib 193 passed, 0 failed, 2 existing opt-in soaks ignored
(2.41s test execution), format, OpenSpec 29/29, reference separation and
diff checks PASS. Four new test functions cover opt-in and stage
provenance, clearing and default-excluded viewer, actual C1 protected/
unknown invalidation and Sensitive rejection at W2, stale document
dispatch, canaries, bounded eviction/accounting and UTF-8 truncation.
Two initial fixture failures exposed the existing C1 distinction:
Sensitive envelopes and contexts are admitted by C1, Protected/Unknown
envelopes and contexts are rejected (context rejection invalidates old
authority). Corrected the tests to preserve that distinction, verify
W2 rejects all nonordinary captures and reran the full suite.
No frozen seam changes. Target 818 MiB, free root 7.9 GiB, aiserver
only. Full native privacy canaries, acoustic, historical parity and
UI acceptance remain open. No active interception or release.

### Selective reading interruption — 2026-12-06

Code candidate: 94e38c1e3012f99db2a5b58d557fd82639919aac.
Previous handoff: 06d3bd1b. D0 integration inspected through f06d8fc9;
shared active-playback lifetime and automatic document retirement wake
remain unapproved. Changed W2 output_port.rs and adapter example only.

- Added explicit submit_interrupting_reading for authorized Interactive
  or Critical presentations. It is not an automatic rule for every
  focus or alert, and never deduplicates by text, timing or provider
  causal IDs. The presentation owner must explicitly select policy.
  Invalid, stale, protected or saturated submission cannot preempt
  reading merely by attempting admission. The new utterance must win
  the existing original-origin fence and commit first.
- Under the same ledger, the successful submission retires previously
  pending Reading inventory and marks prepared/attempted Reading
  obsolete. A prepared payload cannot dispatch; an attempted utterance
  cannot publish more progress. Non-reading output is preserved,
  including separate identical Critical notifications. Native ownership
  and charges remain until abandonment or actual terminal release.
- OutputControl::cancellation_requested checks the exact live native
  tag for global epoch retirement or selective preemption, without the
  ledger. The registered cancellation owner is woken after commitment.
  Native stop must remain bound to the actual native handle/lifecycle:
  do not apply a delayed untagged stop to a replacement. The existing
  global Stop, mute, route loss and C1 revocation remain epoch based.
  This selective policy intentionally does not change the entire epoch
  or falsely mark the otherwise healthy route unavailable. D0 should
  ratify this distinction before live native migration.
- This is a committed-inventory interruption, not complete Say All
  stream authority: it does not prevent a trusted producer from
  separately submitting more Reading using a still-current origin.
  The eventual revision-scoped Say All owner must retire continuation
  authority and fence cursor mutation, using an approved shared
  lifecycle rather than reusing an old origin or creating another
  scheduler. Active playback expiry remains conservatively unchanged.
  Native stop/physical silence and native progress qualification remain
  open. No new document representation, command engine or frozen
  C1/W1/host change.

Three new portable regressions: committed interactive interruption
of active and queued reading with exact cancellation wake, two
independent identical critical alerts preserved and completed, stale
mark rejection and exact drain; rejected stale/unsupported interruption
cannot preempt prepared reading but valid critical interruption fences
dispatch; full count saturation cannot cause destructive preemption
on Busy and independent epoch Stop remains available. The existing
marker stress, history, W1 and C1 suites also pass.

Verification on aiserver: full runtime lib 196 passed, 0 failed,
2 existing opt-in soaks ignored (2.14s); strict runtime Clippy all
targets/features including adapter example, workspace fmt, OpenSpec
29/29, reference separation and diff checks PASS. Target 819 MiB,
root free 7.6 GiB. No native, acoustic, full historical replay or
end-to-end DOC-P01 acceptance inferred. No main merge or release.

### Selective reading continuation generation — 2026-12-06

Candidate 6be186ac19f8000cc2acb6b3922515c8664a6bf8; previous
handoff 1c2e5669. D0 integration inspected through f06d8fc9; no approval
yet for overlapping C1/W1/host seams. W2-owned output_port.rs and
compile-checked adapter example only.

- A monotonic reading generation is stored in the existing W2 ledger.
  Each original OutputOrigin retains it; C1 ObservationCapture records
  it before native acquisition. When a positive C1 pair spans a
  selective interruption, its reading generation is the older one.
  No correlation or non-reading presentation permission is fabricated.
- Successful selective interrupting submission advances the generation
  within the same final commitment/ledger transaction and retires
  existing Reading inventory. Even if no reading has been queued, an
  older retained producer origin cannot commit a subsequent reading unit.
  Pending, prepared, and callback checks preserve the additional fence.
  Plain, marked and history-eligible Reading all use that same rule.
  A stale/unsupported/Busy interrupt cannot advance the generation;
  checked exhaustion is a failure, not wrap or partial mutation.
- Existing independent non-reading observations are not revoked by this
  reading-only transition. Global stop, provider/document invalidation,
  health loss and route replacement retain their original authority
  requirements. No new scheduler, semantic model, producer queue or
  native calls.
- reading_is_current is only an advisory pre-acquisition check. The
  existing producer must retain its original W2 origin, never derive
  another command_origin from a retained W1 command as a refresh and
  never change a Reading continuation into another priority to bypass
  this fence. Native marks still require exact utterance identity and
  reducer-side final cursor mutation authority.
- IMPORTANT remaining D0 dependency: command_origin currently captures
  reading generation when W1 command output is derived, not at W1's
  earlier command admission. Thus re-derivation from a retained W1
  command, or delayed first derivation across a selective interrupt,
  is not mechanically prevented by this slice. Request D0 review of
  carrying original reading generation with the existing command
  commitment/origin and revision-pinned producer lifecycle. No new
  command route, no deadline extension or live Say All activation until
  approved. The existing legacy Say All refresh/replay path remains
  unchanged. Complete long-lived producer/playback authority, actual
  native stop and automatic document retirement notification are open.

Four new deterministic regressions: old origin and clones cannot
resume Reading after successful interruption with zero queued reading;
delayed acquisition/reduction retains old reading generation but
independent critical feedback remains eligible; rejected and overflow
interruptions do not advance generation; actual C1 attested pair across
a reading cut cannot refresh older capture, still delivers its legitimate
non-reading feedback. Prior saturation, LAB-P02 synthetic independent
repeat, marker, privacy, lifecycle and W1 tests pass.

Exact candidate verification on aiserver: runtime lib 200 passed, zero
failed, two existing opt-in soaks ignored (3.47s execution); strict
runtime Clippy all targets/features, workspace fmt, OpenSpec strict
29/29, reference separation and diff checks PASS. Target 819 MiB,
root free approximately 7.5 GiB. No native/acoustic, full historical
parity, actual Say All integration or DOC-P01 closure. No main merge,
release or modification to another lane.

### D0-authorized original command commitment and reading session — 2026-12-06

Binding review be6d9c9cd3b0045571d4953d77cc59b002bfe28f,
docs/allaloud/architecture/doc-p01-interface-review.md.
Exact code candidate 909f2ac27e3513882646fa3599160564676f8d46.
Previous checkpoint 5cd65068. W2 proposal for D0 review; do not merge
overlapping C1/W1/W3 files independently or enable new command routes.

- Move the single reading generation to CommandAdmission's atomic
  watermark. W2 remains its only writer, under the existing publication
  ledger. At original W1 down/repeat commitment, read before existing
  final authority checks and verify unchanged afterward. A cut during
  validation aborts the invisible reservation; a cut after successful
  validation cannot undo the physical pair or committed command, but
  its stored generation remains old. A cut before sampling yields the
  new generation. No additional scheduler lock, allocation, wait or
  provider call on the hook path. All CommandOrigin constructors,
  including focus_read, copy the committed generation. First derivation
  and repeated derivation do not read a later generation. Failed cuts
  have no effect; checked overflow fails before commitment.
- ReadingSession is a noncloneable, independently revocable token,
  started once from a current committed SayAll command. A monotonic
  command-ID watermark rejects reuse/out-of-order older starts even
  after cancellation. One active token; four outstanding logical
  utterances maximum within the unchanged shared caps (matches legacy
  AHEAD+1). The fixture conservatively requires the exact C1-resolved
  revision/object as root and start anchor; no arbitrary descendant
  anchors, native offsets or W3 coverage are claimed. W3 must supply
  actual verified logical units and richer revision-pinned anchors.
- Ongoing reading has its own authority, retaining the original
  command, epoch, route, reading generation, C1 generation/context and
  document epoch. It checks independently current C1 and selected
  output health; it does not extend the short W1 deadline or require
  new key activation. A generic direct SayAll Reading submission is
  rejected: only the session can publish reading. Session cancel/Drop
  atomically retires only its ID and wakes cancellation/work; old
  token Drop cannot cancel a replacement. A successful selective cut
  also retires the active session. Native inventory stays charged
  until exact terminal release. Old marks cannot continue reading.
  Independent health renewal does not resurrect an explicitly revoked
  session or old document/route epoch. Producers must cancel/drop an
  invalid token before attempting a fresh start; no automatic retry.
- DOC-P01 overlapping seam proposal: DocumentEpoch retains one
  cancellation waker; current epoch advance wakes the owner directly.
  New retire_if_current CAS rejects delayed retirement of an older
  expected epoch; authoritative W3 must prove actual committed transfer
  ownership before calling it, never use it for staging cancellation.
  OutputTag carries the original document epoch and the exact native
  cancel check observes retirement even while the ledger is held.
  Compatibility advance retains prior behavior plus wake. Direct
  epoch retirement invalidates old document authority without assuming
  route failure. D0 must serialize with W3's actual generation/coverage
  install and C1 lifecycle publication. Native owner must serialize
  physical stop against handle replacement. No claim of actual acoustic
  interruption or atomic final document/cursor install.
- No new scheduler, document representation, producer engine or active
  interception. Legacy Say All/replay unchanged. The compile-checked
  example supplies start and bounded unit submission, not live host
  integration. Root-only restriction and four-unit lookahead are
  provisional fixture decisions for D0. Reading callbacks remain
  logical delivery evidence, not heard audio; cursor mutation still
  requires W3/reducer final original revision/anchor fence.

Verification: actual W1 committed SayAll fixtures with cut before/after
the existing commitment boundary, delayed/repeated derivation, short
command expiry with five independent C1/output health renewals beyond
250ms, bounded lookahead, exact cancellation/terminal drain, immediate
cancel and same-epoch replacement, old command reuse rejected, document
replacement and stale health recovery. Enhanced direct-document
regression verifies wake with ledger held and late retirement rejection
without manual global stop. Full runtime lib 204 passed, 0 failed,
2 existing opt-in soaks ignored (1.85s). Strict runtime Clippy all
targets/features including example, fmt, OpenSpec 29/29, reference
separation and diff check PASS. Initial compilation found one missed
focus_read CommandOrigin constructor, corrected before final verification.
Target 819 MiB; root free 7.3 GiB; no heavy local workspace/native build.

Open: D0 review and common W2/W3 integration, actual revision-pinned
semantic cursor mutation/continuation, actual native adapter health
and cancellation owners, live observation carriage, exact hosted
workspace and platform/replay/stress evidence, native LAB-P02 and
acoustic qualification. No production completion, no main merge.

### Independent expiry, contention preservation and portable timing — 2026-12-06

Code 5393a9939a067e97016cde22a2e674b36fa645c1; compile-checked
adapter c14b15481136d7cf575618c83fabbb3f4f98e574. Builds on D0
authorized 909f2ac2 and previously published handoff 43698654.
D0 integration inspected through be6d9c9c. Proposed overlapping
command_admission.rs/events.rs corrections stay on W2 for D0 review.

- Existing shared atomic selected-output health proof is now the
  independent timer authority. Same-epoch renewal CASes the previous
  proof deadline and cannot restore a claimed/expired proof. Expiry
  claims the exact elapsed deadline before advancing only the observed
  epoch; a stale timer cannot overwrite a replacement epoch or newer
  deadline. No scheduler lock or native invocation. The cached ledger
  proof is not usable after retirement. Native cancellation checks
  route proof directly, even before the timer runs. Existing resource
  retention and independent terminal obligations remain unchanged.
- A contended C1 lifecycle read is explicitly Busy, distinct from
  definitive stale authority. Ongoing reading retains pending inventory,
  prepared tokens, and exact callback identity on Busy. Non-reading
  feedback can still be admitted. No retry of a native effect or new
  output authority; retain the same tag/event and retry the bounded
  operation. An independently revoked reading session can drain its
  terminal even with the lifecycle writer held. The existing C1 lease
  remains authoritative; no additional freshness registry or deadline
  extension. Native owners need bounded callback retention and actual
  owner wake/retry integration. Poisoned lifecycle is a fault, not Busy.
- Adapter example adds independent timer and explicit exact callback
  retry guidance, plus separate ongoing-session advisory check.
  Neither advisory check authorizes cursor mutation.
- Timing fixture uses actual synthetic C1 observation admission and
  original W2 commitment/dispatch. 1000 cycles, 2000 committed and
  retired utterances, 1000 obsolete progress callbacks rejected, zero
  residual charges. Peak simultaneously charged inventory 2 entries /
  3648 bytes in this workload, not the scheduler-wide maximum.
  Optimized test profile, Linux x86_64, Intel Xeon E5-1620 v2 3.70 GHz,
  8 logical CPUs, aiserver. Final code measurement in nanoseconds:
  capture-to-logical-native-attempt p50 5676, p95 5807, p99 8002,
  max 53814; selective interrupt submission-to-cancel-check p50 815,
  p95 874, p99 899, max 13342; global stop-to-cancel-check while
  scheduler ledger held p50 71, p95 72, p99 74, max 184. The prior
  measurement at intermediate code was slower; no comparative claim.
  These are synthetic in-process stages, NOT native event acquisition,
  actual focus-to-synth, audio onset, physical stop, or RSS evidence.
  /usr/bin/time unavailable on aiserver; no package installation.
  Full 30-minute/8-hour, cold and real-platform benchmarks still open.

Final local verification: runtime library 207 passed, zero failed,
two preexisting opt-in soaks ignored (2.24s execution), strict runtime
Clippy all targets/features including adapter, workspace formatting,
OpenSpec 29/29, reference separation and diff checks PASS. Three new
tests cover independent health expiry with ledger held, 1000-cycle
timing and exact terminal inventory, and actual C1 lock contention
through W1 committed Say All. Target 819 MiB; root free 7.1 GiB.
Prior hosted run 47591188927 at 43698654: RustSec, format/reference,
Linux/macOS portable and Linux/macOS experimental workspace green;
Windows still in progress at last inspection. Hosted OpenSpec
47591191363 green. These results do not qualify the new descendant.

No active interception, new scheduler, competing document model,
budget increase, other-lane edit or main merge. No production
acceptance claimed. Remaining common revision is D0-owned; W3
validated logical units/anchors, real producer cursor commitment,
native owners, modality integration, historical baseline and actual
acoustic/device/real-user evidence must qualify the same source.

### Exact watchdog claims and bounded typed announcements — 2026-12-06

Exact code candidate 80d020ad4e448001f282d087dfcdb44c59c97f2e
(previous qualification handoff 6afea046). D0 integration at be6d9c9c,
W3 latest inspected cbe8b4e3. No new command routes, no other-lane changes.

- The existing native-owner atomic now encodes exact utterance ID,
  failure claim and terminal-seen state. A watchdog CAS must win against
  terminal retirement. If retirement wins, the delayed claim is rejected;
  if the failure claim wins, genuine terminal evidence can drain resources
  but a replacement cannot start dispatch until the epoch transition
  resolves. Duplicate claims and stale epoch changes cannot authorize
  another failure. No ledger wait. This closes the earlier conservative
  owner-read/terminal/replacement gap. Output IDs use 62 bits, monotonic
  exhaustion rejected before allocation; no budget increase. A current
  failure may conservatively retire the old epoch including pending output;
  stale terminal failure/unknown after a reading cut merely releases its
  inventory. Independent actual route failure must be reported separately
  by native health/watchdog evidence, not inferred from stale callbacks.
- Existing Announcement/Line/Part model now supports a borrowed bounded
  rendering reservation; line+part count and UTF-8 byte length measured
  before allocation. 1024 structural items per presentation is a new
  conservative work bound, not a document limit. Existing 16 KiB payload,
  queue count and byte caps unchanged. Preserve historical JAWS role/state
  markers, exact line separation, caller-applied verbosity and short form;
  no truncation. Materialize only inside the existing W2 reservation,
  retain exactly one rendered owned payload; scalar focus uses the same
  allocation boundary. Original authority wins at the final fence, not
  during measurement. The source Announcement belongs to its producer;
  native conversion/SSML, source and provider buffers remain separately
  accountable. No replacement formatter or semantic engine.
- Continuous-read selection now uses existing Command::output_policy_intent
  rather than direct key/command matching; the other eight policy
  operations remain detached until their existing settings/producer owners
  are integrated. Typed presentation is an additional compile-checked
  adapter pattern, not a new live route, language switching or TTS rewrite.
- Four new runtime tests: failure claim/terminal race with replacement
  blocked, stale terminal failures preserve independent alerts, typed
  role/state rendering and intentional repeat with exact byte charge,
  typed protection/budget/final-commit race. One core regression verifies
  exact legacy marker/line equivalence, Unicode, empty lines and byte/item
  limits. Strict Clippy for core/runtime all targets/features, fmt,
  reference separation, OpenSpec 29/29 passed. Combined compile+test
  command hit its 180s limit after Clippy and during test execution;
  cached full lib rerun 788 core passed / 3 ignored, 211 runtime passed /
  2 ignored, zero failures, 0.35s and 2.21s test execution. Adapter-only
  final edit compile-checked before commit. Target 819 MiB, root free
  approximately 6.9 GiB. All work on aiserver. No increased budgets.

Hosted evidence: 47591188927 at 43698654 completed all seven standard
jobs successfully (two optional jobs skipped), including Windows
workspace test/Clippy and both Linux/macOS portable/native-build jobs.
Windows log explicitly reports jaws_parity_matches_baseline,
atspi_parity_matches_baseline, buffer_invariants_match_baseline,
linux_replay_matches_its_baseline and linux_live_runs_match_their_baseline
passed. Unchanged committed speech baselines: IA2 12818/13414, AT-SPI
12549/13414, 392 accepted divergences each and zero errors. Those
are exact earlier revision replay results, not native audio or final
descendant replay. 47592321955 OpenSpec success at 6afea046; CI
47592319523 at that revision has passed command-admission stress,
Linux/macOS portable and native checks, format and RustSec, with Windows
and 30-minute ingress soak still running at inspection. New exact source
needs hosted CI and replay, particularly after bounded renderer change.

D0 common revision: W3 cbe8b4e3 adds broadcast Notify on the SAME
DocumentEpoch transition and wait_revoked currently uses document.1.
W2 adds atomic expected-epoch retire_if_current and AtomicWaker for
native cancellation. D0 should combine into one shared epoch state
with both wake mechanisms; both successful transition APIs must publish
both wakes AFTER advancing the value, with no wake/retirement on stale
expected epoch. Preserve the W3 register-before-check broadcast pattern
and W2 exact tag comparison. Keep transfer cancellation separate from
committed retirement and preserve transfer/credit/pin lifetimes.
No second epoch or scheduler. The shared reading-session start remains
root-only until actual W3 committed logical anchor coverage is validated.
W3 directory eviction/forgotten range is not logical end; do not speak
transport fragments or fabricate continuation. Bind original anchor and
revision at existing reducer's final cursor mutation; no external calls
inside the bounded final fence. D0 alone combines overlapping files.

Acceptance coverage (portable evidence only, not final acceptance):
AC-AA-SPK-01 typed role/state and independent/intentional repeats; full
native state/verbosity fixture open. AC-AA-SPK-02 original command,
session/cut/epoch/marker and exact cancellation; native producer/cursor,
physical stop and LAB-P02 open. AC-AA-SPK-03 voice ID persistence,
fallback/device actual recovery open. AC-AA-SPK-04 typed UTF-8 marker
boundary and renderer, existing legacy pronunciation; new native
language/profile/punctuation path unqualified. AC-AA-SPK-05 health,
deadline, failure and exact resource accounting; actual native device
and acoustic recovery open. AC-AA-SPK-06/07 nonordinary rejection,
history and text-free structural summaries; live input/IME and native
privacy canaries, explicit UI copy/export open. AC-AA-SPK-09 and
SPK-CUES Braille/independent selected modality and actual sound cues
unqualified. AC-AA-VIS-02 geometry remains unqualified. Source-specific
obligations remain in normative acceptance.md. No final production
checkbox or archive. No main merge, activation, release or scope bypass.

Remaining completion depends on D0 integration and native owner
implementations/qualification. Do not extend W1 command lease, count
synthetic timings as acoustic, or independently merge conflicting
W2/W3 runtime patches. Keep legacy rollback path until common candidate
passes acceptance.

### Semantic cursor, payload lifetime and selected route recovery — 2026-12-06

D0 accepts a66ea349 and publishes common review candidate
3a2cfd1139cb33ab3d867f15b34675748796ec3a (integration/review-w2-w3-doc-p01).
W2 continues from its own branch. Exact code candidate
23cc7a67ccff91acd8a4beeb6201c06d85fc42da. The common candidate was
inspected read-only, not merged; D0 retains overlapping runtime ownership.

- Isolated page-line reducer adapter FencedPageReading consumes the
  existing independently revocable ReadingSession and exclusively
  borrows the original VirtualCursor. It does not copy the buffer or
  introduce a scheduler, transport, or alternative semantic document.
  Use actual prelinearized complete BufferLine.speech (the inherited
  line_text path when speech is present). No new rendering vocabulary.
  Source acquisition, richer logical units and original committed root/
  anchor linkage remain W3/D0 integration requirements; a caller's
  fixture buffer is not evidence of native committed coverage.
- Submit the next existing line under the original session and queue
  limit; advance producer position only on successful commitment.
  Each charged Entry records exact line index, original offset,
  node ID and mark. Busy retains the same next unit. Absent/unrendered
  line reports Partial, not end or truncation. No new inventory budget.
  The existing four-outstanding reading limit still applies.
- Native marks for these entries must be delivered to the existing
  reducer via commit_page_line_progress, not consumed in callback()
  and then used as a stale Current permit. This operation verifies
  exact tag/session/stage/registered mark and the pinned line,
  rechecks original authority and native ownership at its final
  bounded boundary, and only then moves the existing VirtualCursor
  using move_to_line. No external effect, allocation, new acquisition,
  native caret action or GUI tracking inside the final fence.
  Busy retains the exact event. A stale/repeated/wrong mark cannot
  move it; generic callback cannot consume a bound line mark.
  Existing exclusive cursor borrow prevents a replacement buffer from
  being silently retargeted. The actual host integration must provide
  the equivalent exclusive reducer ownership across W3 windows,
  without holding an engine lock while waiting for native work.
  Do not activate this fixture in legacy Say All or copy a full
  document to use it. Sentence/paragraph/skim/field reading, initial
  margin announcements, empty-line policy, page-ending word,
  native caret and highlight remain open. Legacy Say All/replay
  unchanged. This is actual virtual cursor mutation in an isolated
  fixture, not complete live semantic reading integration.
- NativeDispatch now mechanically owns its shared Rust payload until
  Drop. The exact atomic payload claim is cleared only after freeing
  its text and releasing its marks Arc, with a wake independent of
  the ledger. A terminal event while payload remains live returns
  Busy. Dropping payload alone never proves native resource release
  or physical stop; the native owner still owes exact terminal
  evidence. The conservative Entry charge includes the fixed native
  dispatch header as well as the ledger header and manifest, within
  existing 64/256 KiB limits. No cap increase. Native converted text,
  SSML, native handles and callback storage remain separately charged.
- Existing replace_route retires the old epoch, sets the replacement
  route and enters a drain gate. route_ready checks the exact route
  revision and actual inventory retirement; health_ticket rejects
  Busy until the old native claim, payload and prepared inventory
  drain. No old route health ticket can reauthorize the new route.
  The single native owner must serialize actual reconfiguration/
  handle replacement; route_ready is advisory, not a permission to
  replay native effects. Fresh independent selected-route probe still
  required. Same-route health loss/recovery behavior unchanged.
- Added exact installed-ID recovery selection using the existing
  VoiceInfo catalog and TtsManager. Duplicate IDs fail; display names
  do not select; missing saved ID yields explicit failure or an
  explicitly permitted locally installed fallback ID. No enumeration,
  network, download, retry or implicit fallback introduced by this
  path. configure_recovery_voice executes one existing backend
  set_voice call, maps uncertain error to OutcomeUnknown, and refuses
  NoSpeech. Selection acknowledgement is not independent route health.
  Catalog identity/provenance, native local/offline availability,
  persistent settings, actual selected device and acoustic recovery
  require native owner validation. Legacy TtsManager fallback path
  remains unchanged; no mixed production operation authorized.
- Compile-checked adapter example demonstrates line binding, progress,
  exact payload release and replacement readiness.

Local aiserver verification: 216 runtime tests passed, zero failed,
two existing optional soaks ignored (2.22s test execution). Five new
regressions: actual W1 committed reading through existing virtual
cursor and four-unit lookahead including Busy/invalid/duplicate mark;
stop/document retirement at final cursor boundary; payload lifetime
vs native release; replacement drain/stale probe; exact voice identity
and explicit fallback. Strict runtime Clippy all targets/features,
fmt, reference separation and OpenSpec 29/29 pass; final adapter edit
compile checked. Target 819 MiB; free root 6.3 GiB. Combined CI
47593919299 at 3a2cfd11 has passed all standard jobs plus shared command
stress; controlled ingress soak still running at inspection. This
does not qualify the W2 descendant. No heavy local build.

Independent modality limitation: a proposed mode/tactile-readiness
patch was rejected by the execution tool before applying; no changes
or tests from that attempt exist. Real independently delivered Braille
and cue ownership remain open. Do not publish shared Usable solely
from a configured or discovered tactile device, or infer speech
health from Braille. Muted-without-alternative and safe passive
remain current behavior. Full on-demand and independent tactile
delivery require the existing owner/route integration, not a second
scheduler or unverified modality promotion.

Native coordination: see w2-native-output-integration.md in this
change for the three W1 owners. D0 reviews this descendant and
serializes the common integration. No common merge, active interception,
production qualification, native acoustic claim or budget increase.

### Bound-line continuity and exact voice-effect regression — 2026-12-06

Code 8d004da55b421f2e8bf03c5f74fd063130360bf2; previous handoff
8fe916af. D0 combined candidate remains 3a2cfd11, inspected read-only
and not merged. W2-owned speech code plus isolated W1 command fixtures.

- An acknowledged terminal outcome does not establish logical reading
  progress. For a bound page line, completion without its exact committed
  mark, any non-completed terminal, or abandoned/stale preparation retires
  that exact active reading session. Subsequent queued units cannot skip
  the gap. The last committed virtual cursor position is preserved;
  no synthetic mark, automatic replay, or new reading authorization.
  Other notifications retain their original authority. Independent real
  backend failure still uses the established route/epoch policy.
  Pending invalidated bound entries reap through the existing bounded
  ledger; no extra queue or budget. The new content-free
  reading_discontinuities counter records exact session retirement,
  separately from native completion/cancellation counts. Current on a
  terminal callback means the terminal was recognized, not permission
  to continue. Recheck the retained session at each new submission.
- Explicit voice recovery invalidates cached applied settings and voice
  catalog before a potentially effective native set_voice call. An
  uncertain error leaves applied voice unknown rather than claiming
  the previous selection remains installed. Preserve the actual saved
  preference, perform exactly one permitted native selection call, and
  do not speak a warning outside the origin-fenced path, enumerate again,
  or instantiate an alternate engine. Fresh route health remains
  necessary. Legacy settings/renderer path unchanged.
- Three regression functions: missing progress/cancelled line preserves
  independent feedback, abandoned preparation cannot skip to a later
  line, and fake existing TTS backend verifies exact once selection,
  missing saved ID, explicit fallback, uncertain effect, no retry,
  no extra enumeration or direct speech, persistent preference intact.
  These are isolated fixtures, not actual native or audible evidence.

Verification: full runtime library 219 passed, 0 failed, two existing
optional soaks ignored (2.26s); strict Clippy all targets/features,
format, OpenSpec 29/29, reference separation and diff checks passed.
Local target 819 MiB, root free 6.3 GiB. D0 combined CI 47593919299
has all standard jobs and command stress green; ingress soak still
running at inspection. Previous W2 OpenSpec 47595573161 green; CI
47595570946 still pending at inspection. These do not qualify this
new descendant. No independent merge, activation, budget increase,
full local workspace build or change to another lane. Real W3
revision-pinned continuation, native owner integration, independent
Braille/cue delivery and physical device/acoustic qualification
remain open. Prior modality patch was not applied; no claim of support.

### Borrowed paragraph continuation fixture — 2026-12-06

Code 3076e9cfbdb4cba8a54d6e48ff5761862c6fd8ae, previous handoff
e22b6586. D0 common review branch remains 3a2cfd11; not merged.

- The existing exclusive VirtualCursor fixture now accepts the existing
  SayAllUnit::Paragraph setting through bind_page_reading_unit.
  Borrow the prelinearized BufferParagraph speech (or stored line speech
  outside a paragraph). The same indexed paragraph selection as legacy
  paragraph_units is used, advancing by line/paragraph boundaries with
  binary searches instead of building a second full-page unit list.
  No new source buffer, speech queue, formatter or budget.
- Original fixed charged entry binding includes the source line and
  optional paragraph index, original offset/node and exact native mark.
  At the final reducer boundary rederive the original piece from the
  exclusively borrowed buffer, verify its binding and original reading
  session authority, then use existing move_to for paragraph mode and
  move_to_line for line mode. Queued admission does not move the cursor.
  Starting inside a wrapped paragraph reads that original whole paragraph.
  Missing/unrendered data stays Partial; sentence mode explicitly
  Unsupported. The existing payload cap rejects oversized units rather
  than truncating them. Fragmentation into complete logical units still
  requires W3 coverage and revision-bound anchors; do not fabricate end.
- New regression uses an actual committed W1 reading command and
  wrapped Unicode paragraph, compares each borrowed utterance to
  legacy say_all_units(Paragraph), verifies native mark-driven cursor
  position, and drains exact charges. This is isolated prelinearized
  fixture evidence, not a proof of all paragraph boundary shapes or
  production continuation across W3 windows. The additional proposed
  oversized-paragraph regression and adapter example edit were blocked
  before execution, so they are not included or claimed tested.
- Local runtime library 220 passed, 0 failed, 2 optional soaks ignored
  (2.28s), strict runtime Clippy all targets/features, workspace fmt,
  reference separation and OpenSpec 29/29 passed. Initial Clippy
  double-ended iterator warning in the new test corrected and full
  verification rerun. Target 819 MiB, root free approximately 6.0 GiB.
  Previous W2 OpenSpec run 47596123660 passed; prior CI still pending
  at initial inspection. No main merge, activation, budget increase
  or claim of native/acoustic/independent tactile qualification.

### Bounded borrowed sentence continuation — 2026-12-06

Code 6acb34339614c0cea8264bb3fd6d4caaba57b506, previous handoff
b3456503. D0 common review branch 3a2cfd11 inspected read-only,
not independently merged.

- Refactor the existing editing::sentences rules into lazy borrowed
  sentence_ranges, and the existing VirtualCursor line sentence
  rendering into borrowed triples (prefix, original text, suffix).
  Legacy sentence_units_of collects the same iterator. Preserve list
  marks as their own piece, link-name split, Unicode byte offsets,
  leading/trailing structural markers and no-sentence fallback.
  No replacement sentence grammar, formatter or full-page unit list.
- Existing bind_page_reading_unit now supports SayAllUnit::Sentence
  alongside Line and Paragraph. Initial selection follows the current
  line's last sentence start at or before the cursor, falling back
  to the previous line or page start when necessary. Only bounded
  original lines are examined. A conservative per-line source inspection
  limit uses the existing 16 KiB utterance ceiling for combined source
  text and stored speech; larger input fails InvalidBudget, never
  silently skips/truncates. This is a fixture work bound, not a document
  limit or a new storage allowance. Iteration can rescan a bounded
  line for a subsequent ordinal; further efficiency/fragmentation
  should be qualified with actual W3 logical coverage.
- Source line, sentence ordinal, original offset/node, and a monotonic
  session-local marker are bound in the existing charged Entry. Borrow
  the selected chunks and materialize precisely one utterance only
  after existing ledger admission/reservation. No new queue, budget or
  cursor ownership. Advance producer position and marker only on
  successful final commitment. The reducer validates the immutable
  source line/offset binding and exact native tag/mark/session at final
  progress commitment, then uses the existing move_to. The original
  exclusive cursor borrow is required, never a refreshed substitute.
  Missing/empty source is Partial or InvalidBudget, not logical end.
  Existing discontinuity policy preserves last committed position.
- New runtime regression begins at a Unicode sentence within a line,
  compares the ordered speech against legacy Say All sentence units,
  checks exact advancing markers, wrong mark rejection, cursor movement,
  and zero residual charged inventory. Existing fixed-expectation core
  sentence/paragraph and renderer regressions also pass. Shared iterator
  comparison alone is not independent historical parity proof.
- Full local lib suites: 788 core passed (3 optional ignored);
  221 runtime passed (2 optional ignored), zero failures. Strict
  Clippy core/runtime all targets/features, workspace format, diff,
  reference separation, OpenSpec 29/29 PASS. Initial full compile/test
  ran 140.51s; test execution 0.43s core and 2.21s runtime. Local
  target 842 MiB, root free 6.2 GiB; aiserver only.
- Prior hosted candidate 8fe916af run 47595570946 completed all
  eight enabled jobs successfully (ingress soak not requested).
  Windows logs confirm both historical replay baseline tests and
  buffer/Linux replay/live baseline checks passed. D0 combined
  3a2cfd11 run 47593919299 completed all nine jobs including command
  stress and ingress soak successfully. e22b6586 OpenSpec green;
  its CI was queued at inspection. New exact source still requires
  hosted workspace, replay and native qualification; no inference
  from earlier source. No production activation or main merge.

Remaining: W3 actual window/anchor coverage and reducer integration,
long-unit continuation without truncation, full field/skim/end/margin
behavior, real native owners, independent modality delivery and acoustic
qualification. Existing isolated fixtures do not establish these.
No other worktree changes or common integration merge.

### Speech mode policy, native offset and terminal receipts — 2026-12-06

Exact code 3ea4e4176f840ff7881fcd5ba14460609cec7559, previous
handoff ad510e9e. D0 combined 3a2cfd11 not merged. Latest D0 integration
review inspected at 9d460f99; no production activation authorized.

- Correct the earlier Windows reliability gate failure: 47596121413,
  Windows job 145915903967 rejected two panic macros in the synthetic
  recovery backend. Replace these with explicit unexpected-call counters
  and error/empty results, and assert zero unexpected invocations.
  Keep all previous exact selection, no-retry and saved preference
  checks. A local Python scan implements the two source reliability
  regex checks from check-sources.ps1 over all nonvendored Rust sources:
  zero violations. This is not the full Windows PowerShell gate.
  ad510e9e CI 47597499231 also failed Windows while the seven other
  enabled jobs passed. Require fresh exact-revision Windows gate,
  workspace/replay and Clippy qualification; do not treat either failed
  run as green. No policy relaxation or source-gate edit.
- Speech mode now uses existing SpeechMode/LessSpeech and the existing
  Command::speaks_on_demand classification, through the original W1
  command receipt (not newly inferred command identity or priority).
  Full mode preserves prior behavior. OnDemand accepts explicit
  eligible command output and ongoing authorized reading, suppresses
  unsolicited observations. Muted suppresses all speech, including
  urgent observations: no hidden priority override. A settings-mode
  transition retires the original epoch/session, drains exact native
  ownership and requires independently fresh route health. A working
  device probe cannot restore speech usability while deliberate mute
  is selected. Existing control stop and backend failure remain
  independent. The settings owner must apply this seam; no new route,
  persistence or live activation. Muted remains MutedWithoutAlternative
  with no qualified tactile owner. No speech permission from a tactile
  probe. Legacy muted-history behavior is unchanged; the W2 opt-in
  dispatch history still only records actual attempts, not suppressed
  presentations. Review the desired silent-history UI policy separately.
- NativeDispatch::native_marks converts the registered exact original
  UTF-8 payload coordinates into existing OffsetUnit UTF8/UTF16/scalar
  units in linear traversal, borrowing the manifest. The reverse
  mapping uses existing offset_to_byte and exact registered offsets.
  Unregistered valid positions return None; invalid byte/surrogate or
  out-of-range positions return InvalidBoundary. Mapping is not proof
  of actual playback progress. Native providers must independently
  establish their callback's handle identity and coordinate convention;
  SSML/pronunciation transformation requires its own verified mapping.
  W3 still owns logical grapheme/anchor validity.
- NativeDispatch::release produces a noncloneable content-free exact
  ReleasedNativeDispatch receipt using a terminal-only enum. Caller
  must independently establish backend resource release BEFORE using
  it; Rust payload release is not native release or silence proof.
  Exact tag/event survive Busy, including global revocation during
  contention; wrong port or duplicate acknowledgement rejected. No
  extra callback queue, text copy or retry of native synthesis.
  Receipt is smaller than the retained native header already charged;
  same bounded ledger inventory remains until acknowledgement.
  Compile-checked example demonstrates new receipt, mode and logical
  unit paths. Native owners retain this exact receipt rather than
  discard/recreate it. Nonterminal event retention and true native
  callbacks still require actual platform owner integration.

Four new regression functions: mode retirement/late probe/suppressed
alert/return to full; actual W1 committed on-demand reading and mode
revocation; Hebrew/emoji/combining-mark coordinate round-trip and
invalid offsets; terminal receipt wrong port/Busy/epoch retirement/
duplicate acknowledgement. Earlier voice-recovery test retains
its exact assertions and now checks unexpected-call count.
Local runtime library 225 passed, zero failed, 2 existing optional
soaks ignored (2.18s). Strict runtime Clippy all targets/features,
workspace fmt, reference separation, OpenSpec 29/29, diff checks and
local nonvendored reliability scan pass. Previous exact core lib
suite 788 passed / 3 ignored, unchanged core source in this slice.
Local target 842 MiB; root free 6.1 GiB. No heavy local workspace build.
D0 common 3a2cfd11 run 47593919299 all nine jobs passed, including
controlled ingress soak and command stress, but this is not native
or acoustic qualification of the descendant.

Completion boundary: production C6 Braille transport/translator and
actual qualified tactile delivery are separate approved ownership
and device work, not emulated by speech health or a second scheduler.
No tactile-only arming, fake delivery evidence or new driver. The
remaining common W3 anchor/coverage and producer integration, all
three actual native owners, native devices and acoustics require
D0 common source and platform qualification. Do not merge D0 into
this lane independently or activate interception. No budget increases.

## Native-ready renderer and independent discovery checkpoint

Code: df62bc110f93dadf6a06a1d043cc50730153bd67 (native-ready TTS),
e13cb344817ca876fee432cf45754d1a2b02f52b (optional discovery and
compile-checked owner example). Prior exact revision 848b6724:
CI 47598863482 passed all eight enabled jobs, including Windows
source gate/workspace/replay and command admission stress; controlled
ingress soak not requested in this run. OpenSpec 47598865828 passed.
D0 combined portable 3a2cfd11 separately passed its nine jobs including
the controlled ingress soak. None of these older runs qualifies the
new descendant or actual native/acoustic output.

The existing renderer now supports checked bounded stage accumulation;
the ordinary renderer retains the same rules and legacy behavior.
Dictionary expansion checks before appending. The native-ready path
borrows the existing selected TTS manager's pronunciation settings and
dictionary, reserves temporary rendering scratch in the same output
ledger and retains only the actual rendered payload. The provisional
scratch estimate is 64 times stage limit plus 8192 bytes, in addition
to exact payload/header accounting. This is conservative logical
accounting, not allocator/RSS proof; it may reject large or contended
units before allocation. Essential retained utterance reserves remain
unchanged; scratch is not an independent guaranteed essential reserve.
No partial/truncated output, new queue or enlarged budget. The native
path rejects ByJaws number conversion, multipart capitals, transformed
internal marks and missing actual start-mark capability where relevant;
the shared bounded renderer itself exercises all five number modes.
NoSpeak/preview paths are not promoted to qualified speech.

A route binds the first committed native-ready manager configuration
revision. Mutation of the existing manager settings invalidates old
preparations. The current owner must still retire/drain its route
before actual native reconfiguration; mixed legacy and fenced owner
activation is not authorized. Native invocation is single-use and
runs outside the ledger, with exact original origin, stage, route,
manager and ownership checks. The existing engine receives its exact
pronounced text once. Successful call return is not a native event.
An uncertain effect claims that exact operation's failure, retires its
authority and does not replay it; native release remains necessary.
The existing cursor reducer can consume the exact logical start mark
only after the actual native owner identifies its callback operation.
Native-ready history remains excluded rather than storing transformed
text as original history. Original history and locale/language-span
integration require separate qualification.

Two fixed discovery records on the existing ledger distinguish Cue
and Tactile selection, unknown, unavailable and PresentUnqualified.
Each selection has its own revision, ordered probe ticket and 250 ms
observation lifetime; disabled/reselected and stale results cannot
revive it. Discovery changes do not modify speech epoch, mode,
inventory or W1 eligibility. MutedWithoutAlternative remains binding
even with tactile discovery. No native cue invocation or Braille
delivery, no alternative output admission, no new scheduler, no fake
release/physical result. Current SoundOutput's boolean asynchronous
launch cannot establish exact native ownership, release or scoped stop.

Exact local code tests on aiserver: 789 core passed / 3 existing ignored;
228 runtime passed / 2 existing ignored; zero failures. Core bounded
pronunciation test covers four punctuation levels, five number modes,
Unicode and expansion rejection. Runtime actual_tts_owner_fixture_uses_
bounded_renderer_exact_call_and_cursor_fence exercises the existing
TtsEngine API through a controlled recording backend, all three reading
units, wrong route/manager, mutation, contention, one call, uncertain
effect and exact cursor/terminal handling. pronounced_preparation_
respects_protection_and_existing_shared_budget covers protected input,
over-limit requests, unsupported marks and pressure. optional_modality_
discovery_is_independent_and_never_arms_speech covers independent
selection, mute, stale/out-of-order probes and expiry. These are
portable fixtures, not actual device measurements. Initial test issues
(line fixture construction and oversized duplicated plan metadata)
were corrected; original essential reserve assertions pass without a
budget increase. Both core/runtime all-target/all-feature strict Clippy,
workspace format, reference separation, diff and OpenSpec 29/29 pass.
Local target 842 MiB, root free 6.2 GiB. Full exact descendant hosted
CI/replay still required.

Windows LAB-P02 coordination: issue #2 comment 7450395146 records
original independent receipt identity, positive same-action correlation
only, no text/time suppression and the D0-reviewed common pin requirement.
W1 previously observed both independent native receipts but legacy
converter still suppresses the second equal-text event. Not accepted.
Native integration handoff updated for all three W1 owners. D0 must
reconcile overlapping common source; W3 actual revision-scoped window
producer, genuine tagged callbacks, device/voice and acoustic tests,
C6 licensed actual tactile owner and safe cue lifecycle remain open.
Rollback: retain original legacy path and previously qualified
848b6724 for W2 review; D0 controls common baseline. Do not activate,
merge independently, archive acceptance, or mark blocked/manual cases
as passed.

## Charged detached rendering and exact native stop

D0 e97c6eb5 accepted b6657e3b and published cc052a64 for combined
review. Prior b6657e3b CI 47602540500 all eight enabled jobs passed.
W2 commits 248daa53, b978935f, bdf2d7cf, b036761c, 1738a5c3 implement
the following. No merge of cc052a64 into W2.

Expensive bounded pronunciation runs outside the short ledger lock.
Three fixed class slots (ordinary/interactive/critical) reserve the
whole peak from the same existing 64-entry/256KiB ledger before
allocation. Count scratch against its actual class and preserve unused
essential reserve of other classes. Same-class preparation returns
Busy; no extra capacity. The single-use token keeps its charge across
stop, mode/route retirement and worker contention until actual release.
Final commitment validates the original origin, route, manager revision,
generation and exact token. The entry is invisible until then, and
scratch releases only as the actual payload commits or the worker
drops its resources. Busy at final publication discards the uncommitted
result and leaves the original producer position for explicit retry.
No implicit native retry or retained secondary output queue. Logical
scratch estimate remains provisional, not allocator/RSS measurement.

FencedSpeechPreparation/FencedPagePreparation let the actual selected
TTS manager reserve a job briefly and release the engine borrow. The
job borrows original source data, shares the bounded existing dictionary
Arc only after reserve (capacity and metadata validated), and has a weak
reference to the actual manager configuration generation. Dictionary
ownership drops before charge; changing/dropping the manager invalidates
old jobs. No unbounded snapshot copies. The page job reselects the
original logical Line/Paragraph/Sentence piece under the exclusive
fixture cursor borrow; drop/Busy/failure cannot advance the producer,
and cursor movement still requires exact native start mark. The fixture
exclusive borrow prevents simultaneous mutation of that cursor during
a worker job. W3 real immutable pin/reducer integration must remove this
fixture limitation and retain actual pending callback identities.

Native manager's actual invocation identity survives logical route
retirement. cancel_fenced_speech uses the original invoked dispatch,
actual manager revision and exact independent cancellation request,
without acquiring the ledger. Once attempted, no automatic repeat even
on unknown native stop effect. No release or physical silence inferred;
actual scoped native engine/client and callback/handle lifetime are
platform owner obligations. Route reconfiguration waits actual drain.

Exact local runtime suite 232 passed, 0 failures, 2 optional ignored;
strict Clippy all targets/features, fmt, reference separation, diff,
OpenSpec 29/29 pass. Core unchanged from previously verified 789.
New deterministic tests cover stalled actual rendering with concurrent
native-ready urgent and interactive feedback, charge retention across
stop, renderer error/Busy/success, detached dictionary/generation/drop,
and exact single-use native stop under held ledger. Extended recording
TtsEngine fixture exercises all three detached reading modes, essential
feedback with an outstanding reading job on the same actual manager,
worker execution, unchanged producer on drop, wrong manager and stale
job rejection, and exact scoped stop on uncertain invocation. No
physical timing or allocator proof; real latency/long logical unit
fragmentation and native provider acceptance remain open.

W3 integration needs exact original transfer->command binding and
transfer-terminal revocation independent of document epoch. See issue
https://github.com/AllAloud/allaloud/issues/3#issuecomment-7450890759
(posted with authorized aiserver itshak account). cc052a64 closed_line
lookup is gap-aware but does not itself grant output. D0/W3 must
approve common seam and pin. Resident borrow, Demand original refetch,
Unknown never end, ClosedEndReceipt only for end. Do not independently
merge or substitute another semantic cursor. At inspection 47603125973
has three failing jobs (Windows, Linux/macOS platform-neutral) and
ingress soak unfinished; Windows owner identified inherited grid/true
catalog failure in its isolated 3cb47061 pin and W3 fix 259aaee0.
Do not qualify combined source from partial CI or assume every failure
has that cause until logs complete. LAB-P02 native case remains open.
No production activation or native/tactile delivery claim.

## Original W3 transfer fence and portable preparation timing

W2 8c1962ce8b52ae19274cffca8537e13ac30f3f40 and
8c63265452f187c86ac7e1109aea39da9d0fb39c. Prior W2 4281c20e
CI 47605388466 all eight enabled jobs PASS; OpenSpec 47605390940
PASS. Prior b978935f also green. D0 cc052a64 run 47603125973
completed with three platform-neutral/Windows failures and successful
ingress soak. D0 corrected the combined branch to cc742fd2 using
qualified W3 259aaee0, as recorded in 37d103f4. No common merge into W2.

W3 94a31455 supplies actual DocumentReadingBinding: exact registered
runtime lane, original root/scope/generation/epoch, cache lease,
same-transfer validation, terminal and independent revoked future.
W2 now has one optional original document fence attached to an actual
W1-committed ReadingSession BEFORE the first output unit; attachment
after any commitment or during a preparation is rejected. This seam
is crate-private. The common source must implement it with the actual
W3 charged binding. Every existing presentation_current check
(admission/final publication/prepared/native invocation/progress)
requires it in addition to W1/C1 authority. Busy is retained rather
than interpreted as current or stale. Definite transfer retirement
revokes only the exact reading session, not independent feedback,
and its retained native inventory remains until actual terminal.
A weak ReadingRevocation handle lets the existing independent
supervisor cancel the same session without ledger/engine acquisition;
old handle cannot revoke replacement. No new cursor, document model,
scheduler, cache or capacity. Fixture-only unbound reading remains
for historical tests, not production authorization.

A real W1 reading fixture exercises attached fence contention at
cursor mutation, final retirement, stale progress, independent alert,
unchanged epoch, exact release, post-hoc bind rejection, replacement
and independent revocation under held C1 write. Portable runtime
233 PASS / 0 failed / 3 optional ignored (2.16s). New ignored timing
fixture run explicitly and PASS, 512 total samples. Strict all-target
all-feature runtime Clippy, format and diff pass. Core unchanged.

Actual source proposal w3-reading-binding-common.patch attaches the
existing W3 DocumentReadingBinding via original W1 origin to the W2
fence, with actual line lookup, exact demand request, and transfer
revocation await. Rustfmt parsed the proposed module and git apply
--check passed on exact W2 source. It is deliberately NOT applied or
compile-qualified in W2: this branch lacks W3 and D0 owns the common
merge. The patch requires reviewed W3 94a31455 or successor. No
arbitrary fabricated binding or full-buffer clone. D0 must compile
and test same-transfer cancellation on the reconciled source.

Remaining semantic cursor integration requires an existing reducer
seam to adopt/borrow W3's immutable PublishedDocumentSegment (whose
buffer() returns &VirtualBuffer). The current VirtualCursor owns a
VirtualBuffer by value. Copying the whole segment or making a new
cursor representation would violate the accepted architecture.
Coordinate D0/W3 shared borrowed/pinned cursor ownership, exact
native marker commitment, continuity across eviction/refetch, and
verified end receipt. W3's current closed_text_unit supports line,
word, paragraph, not sentence; preserve actual complete logical
coverage rather than slicing guessed sentence/long unit. No claim
of live cursor continuation or independent modality delivery.

Portable timing test bounded_pronunciation_timing_fixture, aiserver
optimized dev/test profile, 128 fresh C1 observation fixtures per
case, total 512 samples. Wall time preparation includes reservation,
accounting snapshot, actual existing bounded pronunciation and final
commit; dispatch includes prepared token, begin_native_call and
single-use controlled invoke, not real TTS or audio. Setup excluded.
Synthetic data only. Nanoseconds, nearest-rank percentiles:

case       in/out B    logical peak B  prepare p50/p95/p99  dispatch p50/p95/p99
short       27/41          27800          7587/7848/8716      1164/1209/1305
Unicode    768/1343       144280         97138/101510/106823 1241/1284/1385
dictionary 704/1375       144280        190522/211339/217753 1213/1402/2075
numeric    512/1119       144280        112754/114002/122842 1234/1270/1351

All outputs equal legacy spoken_in, exact release to zero. Initial
dictionary fixture 21 entries was rejected by existing metadata
allowance; final case uses 13 entries. No budget relaxation. These
are supported-workload measurements, not exhaustive worst-case
bounds, allocator/RSS evidence, physical stop or audible latency.
Earlier deterministic stalled conversion test covers urgent native-
ready feedback and cancellation with original reserves. Actual
platform owner contention/acoustic and long logical units remain
unqualified. No activation, main merge, new native owner or
C6 tactile claim.

## Native progress retention, playback control and auxiliary lifetime

Exact code 744314c5fda98d9fbefd9611dd05651c92277afd. Prior W2
b874ffe3 CI 47606690393 all eight enabled jobs PASS; controlled
ingress soak skipped. No D0 common merge.

The existing native-ready operation now retains at most one nonterminal
NativeProgressReceipt at a time (fixed content-free control metadata,
no extra payload allowance or callback queue). It must come from an
actually invoked NativeDispatch, exact registered mark/owner, not
method return. Busy retains the original event; raw duplicate delivery
and terminal overtaking are blocked while the receipt is held.
Wrong port/consumed receipt cannot release or advance the current
operation. Bound marks use acknowledge_page at the existing final
cursor fence. Terminal can be received and Rust payload released
while a progress receipt is outstanding, but exact ledger terminal
acknowledgement waits for reduction or abandonment. Dropping an
unconsumed receipt fails closed using the existing exact native
operation failure claim, unless the operation is already revoked;
it does not acknowledge release or retry speech. Native owner must
retain any subsequent actual events within its existing bounded
resource contract, not coalesce or fabricate order. Generic fixture
callbacks remain compatible; native-ready nonterminal callbacks
before the actual invocation are rejected.

Pause/resume use the original invoked TTS manager and tag, actual
route and current origin. One pending request stored in the existing
charged Entry, no stage change from method return. Only corresponding
actual native Paused/Resumed observation confirms the state. Busy
before invocation performs no effect; unknown native effect revokes
the exact operation without retry. Independent scoped cancellation
and actual terminal remain necessary. No new user command route,
no backend rewrite. Provider-specific evidence of control order
and actual pause/resume capability is still mandatory; the adapter
cannot infer it from untagged is_speaking/reached or method success.

Optional cue/tactile owner lifecycle: two fixed independent control
records (selection revision, exact claimed owner, waker), one
noncloneable token each. This is not an extra scheduler, native
allocation budget, or usable alternative modality. Selecting a
different route/disable wakes and invalidates only the previous
owner; replacement remains Busy until the original actual owner
explicitly acknowledges resource drain. Release requires no ledger
lock. Dropping an owner without release deliberately leaves the
claim blocked for the session: no fake drain, no automatic
replacement. Emergency stop wakes both, and their own checks
also reject dead sessions. Speech mute/route changes are separate;
discovery remains PresentUnqualified at most, and no W1 eligibility
or speech authority changes. Real owner registration with the
existing lifecycle supervisor and native memory/handle accounting
remain necessary; no Windows PlaySoundW global stop or tactile
delivery is supplied.

Runtime library 236 passed, 0 failures, 3 optional ignored (2.17s).
New tests retained_native_progress_prevents_terminal_overtaking_and_rejects_loss,
playback_control_waits_for_exact_native_observation_and_never_retries_unknown,
auxiliary_owner_retirement_requires_actual_drain_without_arming_output;
actual_tts_owner_fixture_uses_bounded_renderer_exact_call_and_cursor_fence
extended to retain original mark through C1 Busy and terminal arrival.
Strict runtime all-target/all-feature Clippy passed; format, source
reliability, OpenSpec and reference separation checked at handoff.
These are controlled portable owner observations, not native provider
or acoustic evidence. D0 common integration of W3 94a31455 and
w3-reading-binding-common.patch still pending; no independent merge.
Native owners must qualify exact callback handle, control order,
bounded event retention and actual scoped device stop/release.
LAB-P02 and C6 delivery remain open. No activation or budget increase.

## Actual common W3 window reading and isolated LAB-P02 bridge

D0 accepted d13741fb and second combined portable baseline, and
authorized f31285d8b0e5e9ad374ac37bcd5b00cb4b1b849d for isolated common
development. Its CI 47613171204 all eight enabled jobs PASS and OpenSpec
47613173119 PASS. D0 d36c7b7b independently accepted that exact reference.
W2 uses the existing worktree, descendant openspec/implement-window-reading-output.
No extra checkout or modification of the D0 common branch.

8bb66231ade238abaaafba71294bc0493b1abcf3 implements actual W3 accepted
closed window reading: the existing VirtualCursor has a default owned
VirtualBuffer and generic Borrow<VirtualBuffer> owner for the same
move_to/move_to_line reducers. ResidentDocumentBuffer holds the original
cache-charged Arc<PublishedDocumentSegment>; no full buffer copy,
parallel coordinate engine, native provider read, or secondary queue.
Original W1 reading session binds actual W3 transaction; raw/unbound
reading is rejected after binding. An exact resident unit holds its
pin through existing charged detached preparation, original commitment,
native mark and terminal drain. One outstanding unit, no speculative
lookahead across W3 gaps. Demand uses actual original W3 descriptor
refetch; Unknown is never end. End requires exact ClosedEndReceipt
and sequential committed progress and terminal drain. Retained progress
on Busy, final original W3 transfer retirement and native owner check
before cursor mutation, and exact old-pin drop outside ledger. Old
transfer watcher can only retire original session; actual combined
test verifies cancellation, replacement and pointer identity of
cursor's original resident buffer. Initial cursor accepts original
host-selected starting line; no arbitrary native anchor inference.

ff21bca728e7af3882b5ced97587f6de2722f576 reuses the existing bounded
borrowed Line/Paragraph/Sentence selection for W3 resident buffers,
including paragraph fallback lines and multiple sentences per line.
Existing sentence grammar moved to read-only VirtualBuffer helper;
no new sentence grammar or global index. W3 41afb461 visitor/global
sentence-index changes remain separate pending D0 reconciliation.
Fixed session-local mark sequence; exact source pin/offset/node state
checked before next preparation and final progress. Same legacy
position reducer for all three modes. No false end with a pending
sentence or unconfirmed mark. Only next demanded window may be
refetched after starting. Wrapped paragraphs/Unicode/independent
legacy renderer oracle tested using actual W3 accepted/refetched
windows; oracle clone is test-only. Oversized units reject without
truncation or advancing; general long-unit continuation and in-line
starting anchors remain open. Actual host reducer adoption and
provider-specific physical progress not claimed.

4081fedb8a4ac5b55b840570a27ba873228c76d6 fixes missing exact runtime
identity on AdmittedObservation: only the actual receiver sets a weak
lane identity after scoped reduction; original capture verifies exact
same registered runtime instance, even identical numerical identities
from separate lanes are rejected. Existing queued item charge covers
the fixed added field. No source watermark/attestation rules changed.
New events::notification_output::IsolatedNotificationReduction is
explicitly a fresh isolated existing bounded C1 lane and sole reducer
for W1 native fixtures. No live extra queue or hook. Retain original
ingress item (existing reservation) through borrowed NotificationReceipt
and NotificationPresentation, bind actual C1 receipt + both original
pre-acquisition captures for a positively attested pair, existing
reduction guard, same W2 detached preparation and actual TtsManager.
One presentation commitment; dropping preparation or Busy does not
renew origin. The fixture presents original text through existing
pronunciation, not complete legacy notification settings/rules or
state-only region update. No claim of native-ready opt-in history
or actual native delivery. No production converter changes.

Exact 8bb66231 hosted CI 47614542830 all eight enabled jobs PASS,
OpenSpec 47614545036 PASS; ingress soak skipped. Exact ff21bca7
targeted combined test plus existing binary runtime suite 274 PASS,
3 optional ignored; strict core/runtime all targets/features Clippy
PASS. 4081fedb full combined runtime suite 276 PASS / 0 failed /
3 optional ignored, strict runtime Clippy PASS. New tests exercise
actual isolated C1 receiver and recording TtsManager, two equal-text
independent reports and one positive pair -> three distinct tags and
three exact calls, retained progress and terminal drain; mismatched
lane rejected. Actual physical native/acoustic LAB-P02 remains open.
Earlier portable core regression suites not substituted for new
exact combined CI. Format, diff, reference separation and OpenSpec
checked at handoff. Coordinated cleanup restored ~14 GiB, targeted
existing cached tests only; no heavy full workspace build, no new
worktree, target ~888 MiB. D0 common reconciliation, actual platform
native callbacks, full reducer adoption, arbitrary/long units and C6
delivery remain acceptance gates. No main merge or activation.

## Native-ready history and misrouted reading callback correction

Exact 84f38197 hosted 47615914907 all eight enabled jobs PASS,
OpenSpec 47615917552 PASS, optional ingress soak skipped. D0
approved common f31285d8 unchanged. No independent repin.

357069ca78f46629435be900216fa8852a7d8f70 extends the existing bounded
detached preparation with explicit history eligibility; ordinary
preparation still excludes history. The original user opt-in and
history generation are captured at reservation, not refreshed after
pronunciation. A clear/disable/enable racing any detached worker
cannot recreate old history. Existing native-ready entry is recorded
only at final original invocation commitment, not dispatch payload
handover; native rejection before invocation never creates history.
Existing legacy fixture history-at-attempt path unchanged. Actual
native failure/terminal metadata retains its existing meaning.
NotificationPresentation::prepare_history_eligible is explicit
trusted ordinary presentation-owner opt-in, not automatic user consent.
Default history off, same item/byte limits, no logging/persistence,
no replay/typing/private-text eligibility. LAB-P02 isolated real C1
receiver/TtsManager test now additionally checks three independent
history identities, exact rendered text and actual controlled start
and terminal status. No acoustic or production history claim.

06dd110d9cb527fe98764bd290c0fbd3cc819f9c separates original transfer
identity from original retirement for retained window callbacks.
W3 binding's crate-private same_transfer is structural Arc identity
only, no authority. Reject wrong session, port, transfer, cursor or
pending tag before consuming a mark. A wrong runtime with identical
public transfer key is tested during actual combined reading; receipt
survives, original session remains current, later correct progress
still passes. Exact original terminal/Busy/final mutation behavior
unchanged. Runtime 277 PASS / 0 failed / 3 optional ignored at both
checkpoints, strict runtime Clippy and fmt/diff PASS. Source
qualification remains controlled portable, no new native backend,
host live integration, arbitrary/oversized unit support, main merge
or activation. D0/W1/W3 acceptance and actual device evidence remain
required.

## Exact resident starting offset

Code aad7589b2963bdd225363f434046a50490303693. Actual combined
BoundDocumentReading::initial_cursor_at_resident_offset accepts the
existing trusted reducer's global logical UTF-8 coordinate and line
ordinal in the exact current W3 transaction. It checks the actual
resident segment, local range, exact line identity and UTF-8 scalar
boundary, then reuses existing VirtualCursor::move_to and the inherited
borrowed sentence start selector. No native-anchor conversion,
implicit rounding, whole-buffer clone, new sentence index or guessed
preceding window. If required previous-window context is unavailable,
returns Partial. Existing line-only initialization remains compatible.
Original transfer rechecked after selecting the bounded start. Cursor
retains initial offset until exact native mark; producer continues at
containing sentence, then existing sequential pin/demand/refetch/end.

Actual combined regression now includes start inside the second
sentence of a resident multi-sentence line, invalid UTF-8 coordinate,
exact legacy remaining-unit oracle, native mark and end. The initial
test incorrectly assumed the first resident line contained multiple
sentences; corrected to find actual multi-sentence line. Full runtime
277 passed / 0 failed / 3 optional ignored, strict runtime all-targets
all-features Clippy PASS, format/diff pass. No production reducer
adoption, cross-window preceding sentence recovery, native offset
mapping, oversized-unit continuation or new physical qualification.

Prior 43e7d488 CI 47616742696 still in progress at inspection:
macOS platform-neutral job 145978483661 failed, other six completed
enabled jobs green, Windows pending. GitHub CLI does not provide
failed job logs until workflow completes; cause unclassified. Do not
claim exact prior or new hosted acceptance. D0 b46d5ab3 approves
isolated Linux provider-wide connection pin, not W2 repin/activation.
W1 Windows native LAB-P02 fixture pin awaiting D0. Disk ~13 GiB,
existing target only; no new worktree or unauthorized merge.

## macOS hosted regression: test fixture stack

43e7d488 CI 47616742696 completed with seven enabled jobs green
and macOS platform-neutral job 145978483661 failed. Exact failed
log identifies stack overflow/SIGABRT in
combined_window_reading_refetch_progress_and_retirement; preceding
core 806/3 ignored, other neutral suites passed. No assertion of
native parity or pronunciation mismatch from this failure.

182cf32b35a95d15103b281f3ede51eab8b4434e corrects test-only stack
ownership: fixed InputOwner in shared command test Fixture is boxed
at construction, not repeatedly moved through large fixture returns.
Both test Fixture constructors updated. Combined W3 regression runs
synchronously except the exact original revocation future driven by
a current-thread Tokio runtime. No change to production InputOwner,
capacities, global test stack, evidence or assertion coverage.
Initial sync-only and whole-fixture-box attempts passed normal suite
but overflowed artificial 512KiB; whole-fixture-box also overflowed
1MiB. Linux optimized test disassembly identified large nested
fixture constructor frames. Final test-only inventory boxing passes
normal full runtime 277 / 0 failed / 3 ignored and targeted combined
regression at RUST_MIN_STACK=1048576. Strict runtime all-target/all-
feature Clippy, fmt/diff pass. Final 512KiB not qualified. Actual
macOS correction still requires exact hosted confirmation.
No new worktree or production activation. Disk remains above floor
(~9.4GiB at inspection); no large local builds. No claim of
native/acoustic or full acceptance.

## Native invocation terminal fence and combined retirement qualification

df19f0d0 hosted CI 47618112846: macOS platform-neutral job
now PASS, correcting the previously observed stack overflow.
Seven enabled jobs completed successfully at inspection; Windows
still running. Do not infer final aggregate outcome.

25e498a1125182adceac61a51cd3cbcca0b4efdf closes native-ready
terminal ordering gap: logical payload handover without actual
invocation cannot certify Completed, Failed, or Unknown. Only
explicit cancellation can retire the unused payload once its
resources are actually released. Existing legacy fixture callback
semantics unchanged. InvalidOrder does not acknowledge a retained
terminal receipt. Wrong events retain exact inventory and cannot
revoke selected route health. Two earlier controlled tests now
invoke the existing native-ready seam before reporting completion;
new test covers all premature terminal cases and real cancellation.

Expanded actual combined W3/W1/W2 regression exercises original
transfer retirement during charged preparation, after native-ready
handover but before actual invocation, and at final cursor progress.
All reject stale effect, preserve initial cursor, retain resources
until worker/native release, isolate replacement from original
retirement. Existing insufficient stage allowance rejects without
advancing, retry uses original authority and actual resident unit.
This is controlled native owner evidence, not physical output.
Full runtime 278 passed / 0 failed / 3 optional ignored;
combined test passes restricted 1MiB stack; strict runtime
all-target/all-feature Clippy, formatting and diff pass.
No new scheduler, memory limit, oversized-unit splitting, native
anchor conversion, host adoption or production activation.

## Retained notification bind and explicit tagged native owner interface

62a9c013 exact CI 47618822330 all eight enabled jobs PASS,
OpenSpec 47618824443 PASS; optional ingress soak skipped.
df19f0d0 CI 47618112846 also complete SUCCESS. D0 0bda4d18
authorizes exact 84f38197 only for isolated Windows LAB-P02;
newer changes require independent review before repin.

2057637a implements D0's requested retained notification bind.
NotificationReceipt::pending_bind retains the original charged
receiver item and both original capture tickets. Single-use
PendingNotificationBinding::try_bind returns the same owner
on Busy using a nonblocking live-state read and the existing
reduction fence, without a new queue, capture or generation.
Only actual successful reduction consumes the receipt. Definite
stale/fault is explicit refusal, not refresh or inferred output.
Legacy bind remains compatible. Actual independent/attested
notification fixture tests held live writer and retry for all
three presentations, no commit on Busy, exact original metadata.

NativeOperationIdentity carries full original OutputTag and exact
manager revision, including unmarked speech. TtsManager passes it
to TtsEngine::speak_tagged and control_tagged only after existing
final invocation/control fences. Default implementations delegate
to existing methods for compatibility, not proof of native scope,
callback identity or thread affinity. An actual qualified native
owner must override, bind actual synth/utterance/stream to that
identity and invoke at the real owner-thread boundary, never enqueue
unfenced later work. Stop/pause/resume receive the same identity;
no new scheduler, engine, native retry or payload budget. Exact
identity is metadata only, not a capability. The controlled
notification recording engine rejects untagged invocation and checks
all three exact unmarked tags and six matched pause/resume controls,
with separate observed progress and terminal release. Existing
legacy controlled fixtures continue to exercise scoped stop.
Full runtime 278 PASS / 0 failed / 3 optional ignored at both
checkpoints, strict all-target/all-feature Clippy and fmt/diff
pass. Actual main-thread AVSpeech owner, native handle binding,
scoped native control and acoustic release still require platform
qualification. No native support inferred from compatibility default.

W3 d319f780 acknowledges exact logical-unit closure/range and
charged pin dependency for oversized reading. Its restricted plain
numeric recovery is not a complete rich logical-unit renderer;
no splitting/rerendering independent transport fragments or new
unbounded storage. Joint review and D0-approved source still needed.
Disk ~6GiB, existing cached scoped tests only, no extra checkout or
large local build. No independent repin, main merge or activation.

## Bounded whole logical unit: conservative resident continuation

4f4e7668 exact CI47621636970 all eight enabled jobs PASS; no
independent native pin change. D0 53c14fa8 authorizes coordinated
oversized unit rendering with W3, original unit and actual completion
fence, no independent new renderer or budget.

78fe0849b1c14264412ebe3dc41881fa735c953f implements an initial
conservative WholeUnitPlan for one complete immutable original source.
Preflight admits ASCII letters/digits/spaces and inherited nonspoken
role markers only; active custom dictionary, ByJaws number mode,
arbitrary punctuation/Unicode and indivisible over-budget tokens
reject explicitly. Only actual ASCII lexical separators are cut.
Built-in respelling, mixed-case, numeric and normalization stages
use the existing spoken_bounded renderer. Eight-byte per source-byte
conservative stage allowance; no full-unit copy or unbounded list.
The caller keeps exact source/settings pinned. Joining normalized
nonempty rendered pieces with spaces equals the whole legacy text
for the qualified subset. Core regression >16KiB source across
4 punctuation x 4 supported number modes x 2 mixed-case profiles,
all exact. This is synthesized-text equivalence, NOT proof of
identical native prosody/acoustic pauses or general streaming grammar.

Actual W3-bound complete resident Line/Paragraph source larger than
the requested stage allowance selects this plan. One original W3
Arc pin, fixed checkpoint, same session/route/manager/stage allowance,
one charged fragment preparation and native operation at a time.
No transport-piece speech or speculative independent unit. Even if
directory evicts original segment, retain original charged pin through
completion; no new demand/reacquisition. No producer advance at
publication; actual start mark only records fragment progress, not
cursor mutation. Raw terminal cannot acknowledge current completed
fragment with valid start mark; use ReleasedNativeDispatch::
acknowledge_window_completion with exact original reader/session/
transaction/cursor. Source checkpoint commits only at actual terminal
release; final fragment moves the existing cursor at the final
original authority fence and advances the producer. Stale, cancelled,
unknown or missing start progress cannot continue. Wrong routing
does not consume terminal; Busy retains it. Final successor unifies
this entry point for ordinary bound units without changing their
existing start-mark cursor semantics; deterministic retirement
immediately before final fragmented cursor commitment tested.
No extra scheduler or change to original 64-slot/256KiB budget.

Actual >16KiB W3 rich paragraph fixture refused by existing
CLOSED_BLOCK_MAX_FIELD=1024 at ingestion (CLOSED_BLOCK_MAX_STRINGS=4096).
Do not weaken admission. Corrected actual resident fixture uses a
roughly 900-byte paragraph exceeding the 512-byte renderer allowance,
starts within that logical paragraph, exact legacy oracle selects
original unit. Tests normalized rendered concatenation, distinct
fragment marks, intermediate cursor unchanged, actual final cursor,
original resident Arc identity after directory eviction, no renewed
source, exact stage-setting rejection, terminal Busy and no raw
completion bypass. Both mid-unit cancellation and deterministic
retirement at final completion leave cursor unchanged; replacement
isolation and resource drain retained. Test-only legacy whole-source
copies are not production allocations. Initial fixture assumptions
(first preliminary unit was shorter) corrected. Actual W3 nonresident
oversized plain closure/recovery, arbitrary rich/sentence coverage,
complex user dictionary, punctuation, Unicode/grapheme continuity,
large indivisible tokens, actual native acoustic and live host adoption
remain open. W3/D0 original-unit source seam requested.

Full local core 807 PASS / 0 failed / 3 ignored; runtime 278 PASS /
0 failed / 3 ignored, exact combined regression at 1MiB stack PASS.
Strict core/runtime all-target/all-feature Clippy, fmt/diff passed.
Existing scoped build cache only, ~881MiB, disk ~6.7GiB at inspection.
No production activation, common/main merge, new checkout or budget.

## Common reconciliation and multilingual whole-unit continuation

D0 71acb694 accepted b590d327 and authorized c0a33a0f0360dba55e32b1148a2b7fc0d3b4ae8a
(common W2/W3 retained reading). W2 fast-forwarded its existing worktree.
Exact common CI47650349230 failed, locally reproduced E0609 in
native_connection.rs:402 obsolete DocumentEpoch.1.notified(). Local
one-line correction 60791137 was identical in full tracked tree to
D0-approved corrected 86d57c5e885696a9cd39c06eb708e24a00fbac65.
Rebased unpublished local correction by exact tree equality, without
discarding work; no independent common branch edit. D0 24745945 approves
86d57c5e for isolated development. New common hosted qualification
separate/pending at adoption. W2 candidate descends from corrected pin.

8d03a49352374cad6f8a0980154d67df13cee7b4 extends the inherited
WholeUnitPlan to actual literal ASCII-space lexical barriers regardless
of Unicode, punctuation and role/context text within bounded runs.
Active dictionary rules without whitespace in actual pattern allowed
(including case-insensitive Unicode whole-word, root and symbol
rules). Rule metadata remains bounded by existing stage allowance.
Dictionary patterns containing whitespace still reject, since symbol
rules may consume the separator; ByJaws mode remains unsupported.
All preceding stages retain actual ASCII space when those rules
cannot consume it; no new grammar or independent transport renderer.
Partition the exact original sentence's three borrowed lead/content/
trail slices without inventing separators at slice boundaries or
copying complete source. Core checks exact UTF-8 slice boundaries.
Eight-byte allowance factor is a conservative source cap, NOT a
universal expansion proof. Before first publication, run every planned
fragment through existing bounded pronunciation under the same charged
detached worker reservation, outside ledger; drop each temporary before
next. Independently recheck original manager and output/session
authority per piece and at final publication. Any empty or oversized
render, unsupported context, cancellation or Busy refuses before first
commit. No extra queue, persistent full-unit text, capacity increase,
or uncharged scratch. Dictionary Arc dropped before reservation on
preflight failure. Same existing pin and exact profile across all
fragments. Ordinary path retains start-mark cursor semantics; only
fragmented final completion commits cursor, including correct next
sentence ordinal (same-line continuation), no early advance.

Core exact normalized concatenation oracle covers >16KiB ASCII source
across prior 32 profiles and multilingual >16KiB source across 4
punctuation x 4 number x 2 date modes with active bounded dictionary
(root, symbol and Unicode whole-word rules), Hebrew/Arabic/CJK,
combining marks, emoji, money/date/numeric punctuation, role slices,
split words/numbers across borrowed slice boundaries. Controlled
combined actual W3 resident paragraph (>512-byte stage allowance)
with Unicode/punctuation/dictionary and sentence (>64-byte allowance)
followed by next sentence, inherited oracle, exact final progress,
retirement mid/final, retained Busy, original pin eviction, wrong
allowance and original replacement isolation. Additional late
dictionary expansion refuses before *any* fragment commitment,
retains unchanged cursor and zero residual output charge. No W3
field limit increase, no source-wide native text/prosody guarantee.
Huge indivisible tokens, cross-space dictionary patterns, empty
render fragments, no ASCII barrier (e.g. many unspaced scripts),
arbitrary grapheme/native prosody continuity and nonresident unit
closure/coverage remain explicit limitations. Preflight validates
the resident subset only, not full streaming grammar.

Exact local core808 PASS / 0 failed / 3 ignored; runtime286 PASS /
0 failed / 3 ignored; 1MiB combined regression PASS. Strict core and
runtime all-target/all-feature Clippy (including indexing/string
slice), fmt/diff pass. W3 PlainUnitReader at 892e33b2 reviewed
read-only; not in corrected approved common pin. Requested exact
repeatable traversal/rewind and immutable original unit closure
for preflight plus render from W3, not per-transport pronunciation.
W1-MAC instructed to use corrected D0 pin, actual owner-thread tagged
invoke/control, original retained mark and terminal reducers, no
synthetic/native submission progress or unfenced async dispatch.
Physical native interruption/completion remains platform-owner
qualification. No retry of previously blocked Mac publication.
No new worktree, heavy workspace build, field/queue/budget increase,
main merge or production activation. Root ~6.6GiB.

## Phrase dictionaries and silent fragment checkpoints

Exact 67f0d81d CI47651990514 all eight enabled jobs PASS; optional
ingress soak skipped. Local successor remains on approved corrected
86d57c5e ancestry, no common/platform pin change.

b4cda9e1661b2762a9d023b4be7aaf65f6989770 extends the existing
WholeUnitPlan with a fixed-size conservative phrase-barrier proof.
Active ASCII dictionary patterns containing literal interior spaces
are supported. When such a rule exists, a cut must be one actual
ASCII space between unchanged ASCII alphanumeric neighbors. The
left neighbor cannot precede a literal space in any active phrase
pattern, case-insensitively (a conservative superset of actual
matching). The existing direction/role/repeated-symbol/built-in
respelling stages preserve those immediate ASCII neighbors.
Actual dictionary selection, first-match order and replacement still
belong to the existing pronunciation pipeline. No source-sized
separator inventory, no extra grammar, no invented spaces at
borrowed slice boundaries. Missing safe separator within original
allowance refuses; no arbitrary phrase split. Leading/trailing
whitespace-bearing patterns and non-ASCII patterns containing literal
spaces remain unsupported; arbitrary no-space token and ByJaws
numeric mode also remain open. Existing single-word Unicode rules
retain their earlier qualification. Core exact whole-source oracle
uses >16KiB repeated phrase source, mixed case, overlapping rules,
built-in spacebar -> space Bar followed by a phrase, double-space
phrase and deletion rule; four punctuation levels x three stage
allowances, borrowed slice crossing a word. A phrase with no eligible
separator inside its original allowance refuses. This is normalized
text equivalence, not native prosody/acoustic parity.

3660f4cd4f992a1683dccc39c349337d50034e4c handles silent pieces of
a fragmented resident logical unit inside the original detached
render reservation. First preparation still preflights EVERY
candidate before first publication. Subsequent preparations inspect
only the original next audible candidate and following silent
pieces up to the next audible candidate. Each temporary is released
before the next render; the selected audible piece is rendered once
for publication after validation. Fixed range metadata only, no
persistent rendered copies or extra queue. Leading silent source is
included in the first genuine terminal checkpoint, interior/trailing
silent source in the preceding genuine terminal checkpoint; no
fabricated native tag or start/completion for silent ranges. Only
the final actual audible completion may advance the entire unit's
existing cursor; Busy and original retirement semantics unchanged.
Entirely silent fragmented units return Partial with no speech,
cursor advance or residual ledger charge (ordinary silent behavior
unchanged). Actual W3 combined regression adds >512-byte resident
paragraph with phrase dictionary and deletion rule; verifies
leading, interior and trailing empty renderer results, exact
legacy concatenation, no empty native call, old pin after eviction,
cursor unchanged at intermediate marks and committed only at
last genuine completion including silent suffix. All-silent case
refuses, zero charge and no native call. Existing multilingual,
sentence, late expansion, final-race and replacement cases retained.

Exact local core809/runtime286 PASS, zero failures, three optional
ignored in each; targeted combined fixture at 1MiB stack PASS.
Strict core/runtime all-target/all-feature Clippy (including
indexing/string slicing), fmt/diff pass. W3 b13f9cf2 supplies requested
repeatable traversal/rewind on separate unapproved branch; review
with D0 before adoption. W1-MAC reports staged actual main-thread
tagged adapter and requests existing-ledger backing allowance;
actual selected TTS manager/physical native qualification pending.
No claim of completed nonresident grammar or native delivery.
Root ~6.3GiB; existing cached scoped tests only. No W3 field/queue/
memory limit increase, no new worktree, main merge or activation.

## Native backing reservation and initial nonresident output candidate

D0 accepted 6e55e1b6 and W3 repeatable input b13f9cf2, approved
42c7ca92d80e4fafd4a0938a43e5e936ac3dc35d. W2 fast-forwarded the
existing worktree. Exact common CI47654803374 all eight enabled jobs
PASS; OpenSpec47654806151 PASS, optional ingress soak skipped.
No independent common/native repin.

fb5237a7aa6063aef41d8b6dda5963c83833a959 implements single-use
TtsManager::reserve_fenced_native_backing for the original selected
operation. Exact tag, route and process-local manager revision checked
before native construction; no second slot. Additional supported
capacity charged to the same entry using the existing class ceiling
and unused urgent reserves. Token retains exact operation identity,
reserved bytes and ledger owner. release_after_drain requires matching
identity and genuine backing owner evidence, retains charge on Busy,
rejects repeated/foreign release. Terminal acknowledgement blocks
until both shared payload and separately reserved backing have
drained; release after original interruption/route retirement remains
possible. Released unused backing cannot subsequently invoke.
Abandoned token fails closed by revoking the original operation and
retaining the charge; no automatic Drop-as-drain/retry/replacement.
Actual native owner must measure supported operation capacities and
retain real buffers/handles, including partial construction and delayed
deallocation. No numeric production allowance, opaque AVFoundation
allocation bound or route-lifetime capacity claim. Compatibility
invocation remains unchanged, not qualified unreserved native backing.
Two targeted tests verify original ceiling, independent urgent class
headroom, Busy, wrong manager, exact drain, interruption and abandonment.
Full runtime293 PASS at this checkpoint. Mac/D0 interface communicated.

3bfc5b075f45bd66aa858afbd33725b8f5d71db5 extracts the same
WholeUnitBarrier for resident and streamed original source. Unicode
multiword dictionary patterns now allowed at certified literal ASCII
space cuts between ASCII alphanumeric neighbors; conservative ASCII
left mask includes possible Unicode lowercase mapping (e.g. Kelvin K).
Leading/trailing whitespace patterns still reject. Preferred fragment
size preserved; if no eligible preferred cut, use a safe boundary or
whole remaining run within actual stage ceiling, subject to complete
bounded renderer preflight. Supports previously refused indivisible
runs exceeding preferred size but fitting actual stage, not arbitrary
oversized unspaced tokens. Same inherited grammar, no new matching
rules or extra allowance. Exact core multilingual phrase/long-run
oracle PASS at two allowances and punctuation levels; prior phrase/
Unicode/borrowed-slice regressions retained.

0078d44ef792b1fd8bbda40859b6597cd96c6a8c stages actual isolated
nonresident closed oversized plain Line output path using approved
PlainUnitReader, not independent transport-piece speech. Original
BoundDocumentReading exclusively selects one exact closed line before
resident cursor initialization. PlainUnitExtent is field-local, not
a fabricated VirtualCursor coordinate; no global cursor/end claim.
Same existing charged worker (actual stage source upper bound, no
placeholder payload) owns bounded source assembly and pronunciation
temporaries; exact intra-slice checkpoint across original W3 pins.
Only actual literal separators using shared barrier with left/right
context, never transport edges. First pass preflights every candidate,
one exact rewind on exhaustion, second traversal uses same profile
and actual W3 input consumption. Demand/Unknown explicit, caller uses
existing W3 recovery. No whole-unit allocation. Native-ready audible
payload committed to existing ledger, one outstanding tag, exact
retained commit on Busy, no empty utterance. Silent source attached
to following audible checkpoint; last audible payload retained through
silent suffix to original exhaustion. Entirely silent unit refuses.
Exact NativeProgress Mark and ReleasedNativeDispatch::
acknowledge_plain_completion required for source checkpoint, existing
terminal fence and native backing drain apply. Completion reports
exact original closed extent, not semantic cursor progress or a
document end. Actual host mapping and continued nonresident cursor
integration require coordinated review. Ordinary resident unit start-
mark and fragmented resident final-completion semantics unchanged.

Retained finish_payload helper leaves actual prepared payload and
original permit intact on Busy and transfers ownership only after
final existing authority/manager fence. Initial implementation storing
full PlainFragmentBinding inline enlarged every Entry; existing
critical_reserve_preserves_count_and_byte_headroom failed at background
slot57, entry charge3120. Corrected by separately allocating/charging
exact plain fragment metadata only when used, compact native backing
state (nonzero revision/u32 capacity within unchanged256KiB cap).
Existing count and byte reserve regression now PASS, no weaker test
or raised budget.

Exact final local core810/runtime293 PASS / 0 failed / 3 optional
ignored each; prior resident combined regression at1MiB stack PASS.
Strict core/runtime all-target/all-feature Clippy, fmt/diff pass.
New actual nonresident end-to-end fixture edit was blocked by the
execution environment, not applied or retried. Existing test counts
do NOT establish actual new nonresident rendering, recovery, retained
publication Busy or native terminal qualification. Treat 0078d44e as
compile-checked staged candidate, not accepted output path. D0's
new b3f44ca4 recovery development approval noted, not independently
adopted. Remaining general oversized indivisible/no-separator runs,
Unicode phrases without certified ASCII cuts, edge-whitespace patterns,
nonresident rich/sentence/paragraph closure, actual native acquisition/
acoustic qualification and global semantic cursor mapping open.
Root~6.9GiB. No new worktree, heavy workspace build, field/queue/
cache/budget increase, production activation or common/main merge.

## 2026-12-06 W2 continuation

322e7140 and 581a91ba published on the existing isolated branch.
581a91ba hosted CI 47672094360 eight enabled jobs PASS, OpenSpec
47672097277 PASS. Dedicated original nonresident regression was added
through permitted new W2 test-module work; earlier blocked edit was
not retried or bypassed. Full runtime 296 PASS at that checkpoint,
1 MiB stack targeted regression PASS. D0/W3 coordination issue 3
comment 7460673646 and native-owner issue 2 comment 7460442328.
Shared common input reference remains 42c7ca92; approved W3 b3f44ca4
awaits a D0-reconciled combined successor, not independently merged.

Practical bounded numeric and explicit presentation work uses the
same legacy renderer and existing manager/ledger, no new renderer or
budget. Core 811 PASS in initial numeric qualification, runtime 297
PASS including explicit presentation text/pitch/generation test.
The combined plain-line regression passed both ordinary and number-word
modes, two retained recoveries each, five audible fragments each,
with delayed controlled adapter-owned backing gating terminal progress
and cancellation. Initial test identity shadow warning corrected by
asserting exact reserved/invoked identity. Exact final strict checks
and hosted workflow are separate evidence.

Controlled timing fixture, 128 samples per case, preparation p50/p95/p99
in microseconds: short 8.187/8.381/11.740; Unicode
99.310/103.396/112.373; dictionary 198.624/221.773/249.754;
numeric 114.585/119.956/130.271; number words
130.944/151.995/162.064. Number-word input 272 bytes, output 1175 bytes,
logical peak 144304 bytes, dispatch p50/p95/p99 1.379/1.542/2.076 us.
Original nonresident fixture 137 source bytes, five fragments, two
controlled recovery queries, observed first logical publication
278 us ordinary / 426 us number words and total 455/637 us in one run
with delayed controlled backing. These are portable CPU/ledger
observations, NOT physical first-audible, OS acquisition, acoustic stop
or native teardown timings. Native platform capacity and physical
qualification, global cursor mapping, original language-span evidence
and marked capital runs remain open. No production activation.

## Third common preview reference: original tag and semantic completion

D0 binding coordination issue6 comment7462536431 authorizes compatible
isolated 5979e6d732d5881b7639b7299bd0623e4e9689b9. It includes exact
W2 b27019d6, W3 b3f44ca4/f5136253, W1-HOST fa491321 and W3-TEXT
d0eee05f. Combined CI47685484847 eight enabled jobs PASS (soak
skipped), OpenSpec47685493148 PASS and focused native text
47685500261 PASS; not native product output qualification. Existing
W2 worktree merged the approved isolated reference, no common/main
branch edits. Prior 88d6ac58 was also incorporated in this worktree;
24737fd9 completes the staged W3 closure/full-cache correction:
recover exact missing line closure before opening; use the existing
W3 separate metadata/resident limits. Explicitly evict original
resident content (not metadata/demand) while retaining exact pending
piece, then retry installation. Abandoned acquired/unvalidated
reply retires only original W2 reading; unused withdrawal is harmless.
Actual four resident slots/64 metadata test, 38 interior recovery
demands, five audible fragments, exact original text/progress.

e7f4755bc2079555643b0dfc0948dc4fd29990a8 implements the requested
OutputPort::original_tag_pending. Exact port incarnation/session/full
tag. Busy never means absent; existing reap_pending only, no forced
native retirement or inferred backing drain. Test prepared withdrawal,
unrelated queued/critical/active inventory, foreign port, contention,
late callback, interrupted backing retained until genuine terminal.
W1-HOST 97c039d1 incorporates the seam (3e4af793) and owns exact
retired-session reconciliation and actual owner drain. See issue6
comments7462724324 and7462753638.

30cdc9f6a5daacdfc98f0bc1d2b44ec71ae79d97 maps genuine current
Completed+original mark at the existing terminal boundary using W3
pinned_cursor_anchor, including original already-retained pin after
directory eviction. Ordinary resident start-mark cursor mutation
unchanged; optional terminal observation uses that same cursor and
does not mutate it a second time. Fragmented resident maps and moves
only on final genuine completion. Unsupported mapping remains absent;
Busy retains terminal; retired/misrouted receipt cannot mint anchor.
BoundDocumentReading::completed_window_anchor requires exact last
completed tag and still-current original session/transfer. No caller
offset or revived authority. PlainUnitReader::global_unit mapped only
inside actual final original terminal via binding.plain_global_unit;
no mapping from input or start-mark consumption. Existing original
fixture now verifies mapped node/global UTF8/line, eviction, intermediate
and final marks, real writer contention and retirement. Local core821
and runtime302 pass, both 1MiB stack regressions pass. W1-HOST owns
exposure through its existing reducer; no independent cursor.

faf7f24bdd309d5f723075579556194fd289f87a extends exact plain-field
reading to sequential closed lines under the same original session,
route, manager revision, stage allowance and monotonic mark. Only
genuine final terminal unlocks next line. Repeated/skipped line or
changed profile refuses; original closure recovery remains exact.
Stage-fit plain line assembles within existing reservation and renders
the whole source once through inherited grammar, rather than splitting
it or unnecessarily rewinding. Resident ordinary start-mark behavior
unchanged; nonresident plain global extent is still terminal-only.
BoundDocumentReading::completed_plain_unit observes last exact tagged
completion after unit owner drains; at_verified_plain_end requires
independent original W3 provider-end receipt and exact next-line total.
Actual two-line 191-byte fixture: first seven fragments, second one
utterance, legacy text and global coordinates including original
newline, monotonic marks, no false end or skipped line.

841ec324936fdf5b65f29384e3fb4109da0e589f adopts W3 f5136253 optional
exact adjacent frozen fragment replay in existing FencedPlainRefetch:
reserve_refetch_reusing_fragment opts in; reuses_original_fragment
distinguishes retargeted original charged reply from real acquisition.
Reused reply rejects native_destination/new length and finishes with
same frozen observation. W3 sole exact descriptor/serial/extent/digest
checks remain authoritative; Busy retains same raw/pending owner.
Incompatible original source/adjacency drops raw before a permitted
fresh exact demand; no extra worker. Raw released at resident/input
boundary, raw fragment end, rewind, Unknown, retirement and before
publication/awaiting output. No new cache, query queue or native owner.
Four-slot actual fixture: 38 interior demands with 38 original queries
without reuse; same 38 demands, 6 original queries +32 exact reuses
with optimization (84.2% fewer interior controlled queries; initial
closure recovery separate). Five identical audible fragments, exact
legacy result and terminal coordinates. Actual writer Busy at reserve,
prepare/seal/install, full-cache install and publication preserved.
Retirement during reused reply refuses late install and drains output.
First logical publication ~0.889ms baseline / 0.771ms reuse in one
controlled run, total ~1.388/1.430ms; not proof of native latency or
CPU speedup. Final both original W2 output and W3 cache drain checked.
Core821/runtime303 PASS, strict core/runtime Clippy, fmt, reference
separation, OpenSpec, 1MiB stack regression. Exact hosted successor
qualification separate. No additional field, memory, disk or queue
allowance. No full corpus checkout or main merge.

Remaining actual host/provider work: W1-HOST existing registered owner
composition and reducer exposure, exclusive original builder/reader
lifetime across service polls; no unsafe self-reference or new cursor.
W1-MAC local b01e102d reports concrete main-thread/non-Send versus
worker SharedReadingOwner placement issue, no actual native execution
or previously blocked publication retry. W1-WINDOWS actual host route,
LAB-P02 and backing capacity/release remain owner acceptance gates.
Physical first-audible, scoped interruption and actual native teardown
not established by portable tests. Marked multi-run capitals,
automatic language span evidence and general pathological >stage runs
remain explicit limitations, not preview prerequisites inferred here.
Release HOLD, no production activation or product gate claim.

## D0 fifth: owned original continuation delivery

D0 issue6 comment7464396237 requires owned continuation as critical
path; recovered unpublished narrow four-file implementation on
5afea688. Published exact19e36d980fdb21a4cea644b49baea8d593635b57
after full runtime303 PASS / 0 failed / 3 ignored, strict scoped
Clippy/fmt/diff, all four actual plain-line regressions at1MiB stack.
Original bounded history, sequential global anchor/end and native
backing tests retained. Owned unit has exact weak authority and
active-unit token; short-lived PlainReadingContext for each poll.
Owned recovery transfers original W3 builder from host Option slot
only after successful reserve, same exact serial and frozen reply;
Busy preserves original ownership, wrong routing refuses, explicit
install/withdraw rejoins same empty slot, loss fails closed. No
self-reference, second scheduler/cursor, new W3 owner or budget.
Four-slot replay fixture 38 demands -> 6 original queries +32 exact
reuses (closure recovery separate), same five audible fragments.
W1-HOST/D0 handoff issue6 comment7464841401; OpenSpec47701013986 PASS,
exact CI47701010936 dispatched, no acceptance before completed run.

Fifth common ce3c240ea7d4f4b3494a9b78779221b465006f75 exact
CI47697901736 all8 enabled green. Clean isolated W2 merge93e58ebb,
strict core/runtime Clippy and formatting passed. Combined local
core/runtime test-build reached180s limit during concurrent server
qualification; not counted as test failure or pass. Scoped exact
runtime rerun309 PASS / 0 failed / 3 ignored, four plain-line
regressions at1MiB stack PASS. Scoped exact core rerun824 PASS / 0 failed / 3 ignored.
No common/main branch edit or native repin.

Native Windows evidence reviewed from cf80cb02/f22616a8: plain
render_sample requests no file-stream events; selected native owner
corrected destination event interest and independently verified
actual voice queue registration. Exact47701014309 failed both x64
and ARM64: notify=queued=0x240000006, max queued0/signals0, neither
START nor END, despite actual PCM position136536 from0 and successful
native status/completion event. Default endpoint absent0x80070490,
original GetOutputStream0x8004503A. The successful sample file
render does not qualify actual lifecycle events; no proof of precise
driver cause or acoustic effect. Communicated evidence and supported
native destination requirement to D0/W1-WINDOWS issue6 comment7464950304.
No native edit, policy bypass, invented event or increased deadline.
W1-MAC local40d580fd review acknowledges exact separate plain mark/
terminal seam; native selected route/input evidence still unproven,
publication restriction preserved. Host owner integration pending
D0 review of19e36d98; no production activation or release. Disk
~9.6GiB at inspection, existing allocated worktree, no heavy build.

## D0 sixth: exact accepted common and host/native owner review

D0 binding issue6 comment7465400664 accepts exact W2 edd23a17
(CI47702037762 all8 enabled, OpenSpec47702041386 green) and
19e36d98 (CI47701010936/OpenSpec47701013986 green). Sixth common
1c65c13a81dd530ca816d6e35138496d31877893 exact CI47704822784
all8 enabled green, OpenSpec47704832940 green. W2 fast-forwarded
existing isolated checkout. No independent unapproved common merge.

Reviewed exact W1-HOST 54495df05199067eead4bfca7f36714b7e744e0d
and 58ca5b173e7b9d5016c22083d7b69fdfb1b17c48. Same original
builder Option transfers into FencedPlainRefetch only after exact
reserve and rejoins only after exact install/withdraw; no independent
input-derived coordinate. Short original context; host checks exact
transfer/tag before mark/terminal. Plain mark generic retained ack;
terminal exact W2 plain completion; intermediate fragment terminal
does not mint global extent; final terminal yields original W3 unit.
End requires original verified provider receipt. Early unattached
retirement preserves builder, native transport mark is tag.id
translated to actual logical mark via logical_start_mark. Correct
source seam; exact host regression observed passed on macOS
portable job146272149375 of 47709666242, runtime310/0/3 ignored
per W1-HOST. Successor hosted47709973205 still pending at inspection.
Requested actual integrated host delayed backing and retirement
coverage, same pending tag and receipt through Busy, no premature
global completion or native drain (issue6 comment7466095724).
Do not infer product acceptance. W3 existing published plain
builder restricts to sole plain paragraph, so unsupported rich
global-coordinate mapping cannot enter this seam. No speculative
grammar change or new W3 credit interface for unused providers.

Windows f22616a8 failure remains exact. Microsoft SAPI AudioOutputStream
documentation (ee125635) explicitly distinguishes ordinary audio
events from file output; ISpNotifySource (ee450841) Win32 event
notification needs no window message pump. No evidence of a missed
consumer notification or benefit from same-file-route mask/deadline
changes. Read-only active render endpoint enumeration independently
from missing default is appropriate; only an already supported
explicitly selected actual endpoint/token or an authorized non-founder
Windows native environment may qualify real tagged events and stop.
Repository-visible self-hosted runner count zero at inspection.
Existing OneCore driver uses default WASAPI endpoint, not an
endpoint-free tagged substitute. Do not install drivers/change
defaults, bypass policy, fake START/END or infer acoustics from PCM.
Exact prerequisite communicated issue6 comment7466111370; actual
endpoint and independent acoustic proof remain unestablished.

Linux defac239 review: Wire accepts exact 225 message, 701 client/
start, 700 mark, 702 completion or requested 703 cancel; retains
original outstanding CANCEL reply and rejects foreign/order.
SelectedSsip reserves SEND_CAPACITY before native construction and
requires actual witness.released(identity,message,terminal) AND
wire.finish before release_after_drain and original terminal.
Conditional correct seam, not implemented concrete selected witness.
Private two-client cancellation and descriptor/PCM evidence does
not establish remote operation/queue/handle release. Need exact
post-ticket native selected-route witness and original daemon-side
operation drain evidence, bounded/nonblocking, no reentry into
wire mutex. Keep fixed route-lifetime and per-operation capacities
distinct; no opaque OS allocation claim. Retain original health
ticket and sampled evidence on Busy, no fresh ticket for old sample.
250ms lease unchanged; no extra probe speech during active native
operation. Issue3 comment7466111604. Existing rich scratch credit
sufficient for current Linux fixture; narrow plain scratch_pool
only with actual provider need and W3 coordination.

Mac sixth local b903408c exact numeric UTF8-range conversion staged,
pure converter tests only, no native SDK or selected AVSpeech proof.
Earlier publication restriction stays; no founder machine or bypass.
W1-HOST owns actual executable attachment and qualification, native
owners own actual selected route/terminal/backing proof. W2 completed
assigned source review and precise blocker identification; no
additional independent renderer work requested by D0. All production/
main/release gates HOLD. Disk ~8.6GiB; no extra heavy local builds.

## Eighth common and sealed founder guest handoff

D0 accepted eighth f1d3f8ab2f951f9946c865421710dacf3b6d6976:
CI47776248007 all8 enabled PASS, OpenSpec47776257822 PASS,
native text47776267528 PASS. Integrated the accepted reference only
into isolated W2 branch c92932de after owner requested continued
work and disk recovery restored ~11GiB. No new shared runtime code,
heavy build or unrelated platform repin. D0 accepted exact
5694c9fd integrated delayed backing regression. W2 source review
remains scoped; no full physical allocation or acoustic proof.

Founder TESTING ONLY authorization per issue6 comment7475795133:
single D0-coordinated slot, exact approved sealed artifact, no local
build, no settings changes/installation, no incumbent screen reader
disablement, no unrelated user data. W2 verified prior Windows
build-only47714396035 artifact inventory empty and existing
interactive script requires cargo build, so neither satisfies that
slot. W1-WINDOWS asked for actual exact hosted artifact, hashes and
dependencies (issue6 comment7476056365). New W2 qualification files
provide read-only streaming exact executable digest + PE machine
header verification (7 synthetic in-memory unit tests pass; no real
native executable tested), and standalone no-build guest procedure,
with independent native receipt and physical evidence distinctions.
No new PowerShell launcher or duplicate build workflow. Guest
readiness, actual binary and D0 slot remain open.

Stock UIA notification and Linux selected health review exact
issue3 comment7476056955: legacy text-only two-second suppression
loses independent equal-text notification, positive stock source/
action lineage not proved by ordinal, foreground, activity presence
or processing. Existing W2 scoped seam unchanged; require actual
ordinary source evidence and same-action proof, refuse unknown.
Linux723daadf retains original health ticket/sample across Busy;
review found health error before report can leave old positive
authority during output.poll. Native owner must revoke/fault before
new dispatch, preserve exact original cancellation and real backend
retirement. No speculative W2 renderer, owner-lane edit or denied
operation retry.

## Ninth checkpoint: independently verified corrected Windows artifacts

D0 binding issue6 comment7476598383: ninth isolated common
3d788583b7f5971d9ee40cb243d980cdb2903404, OpenSpec47782795508 PASS,
combined47782782934 seven enabled green, Windows pending at review.
No adoption before exact combined acceptance. W1-HOST fa2b4ef6
excluded: Windows47779979904 310 pass/1 fail, existing rich
committed reading line841 Stale vs required Busy under actual
writer after exact terminal. No inferred causal link to startup
change. W2 original authority checks definite retirement/health
before C1 contention; elapsed 250ms fixture health is plausible,
not proven by log. W1-HOST398e12eb exact fixture-only correction
reviewed: same actual exclusive lock for positive probes, retain
independent cross-thread retirement/replacement, renew controlled
same provider/route only while original session current, generation
and output state/epoch unchanged, explicit pre-anchor diagnostic,
exact Busy/tag/anchor/accounting assertions retained. Source review
accepted, CI47784281693 pending, no retry-only or lease increase.
Startup successor still requires D0 acceptance.

W2 independently downloaded actual corrected private archives from
47781316771 (both native build/source-gate jobs success). Each zip
contains exactly four expected members. Independently verified archive
digest, actual exe streaming SHA256 and PE32+ native machine, exact
runner and markdown from reviewed git tree, manifest source/common/
target/run, actual lock and four fixture source hashes. No executable
or runner execution. Only own temporary staging files removed.

Source 8490956f1f1e320c27df098b3ebcaa6ee257a58c
Common f1d3f8ab2f951f9946c865421710dacf3b6d6976
Lock 61375f29a75e79a697fb9a95d1a814883d08d73c5b3c740ccc0e6bc1101d4f50
Runner 2a7127eb792dfc3ab5106f757007124de2c5298dd95380174093500c37502a72
ARM64 native job146500702469, artifact16041928184:
archive5893748 bytes SHA256
4094f3258b241a4560f6ab8d512e562eebc79bec13c78d345f0d795afb552160
exe14611456 bytes SHA256
c6b32fcc5fb0b45b5637d38fae2959b98fe9f0f0d7b71e541db4839ee79366a1
PE machine AA64.
x64 native job146500702092, artifact16041139881:
archive6202588 bytes SHA256
9f46ebb4ff6c385354e981410b6083c37e3a7d0c0b4af05ea7926493bce798b6
exe16600576 bytes SHA256
494f6f82c022aeb4b00c5e02978cb3e7ade23a856ba1a799463b681e64403df1
PE machine 8664.

Exact safe-stop delta reviewed: negative original context/health
cuts authority before new acquisition/report/dispatch; same original
owner service/receipt retained. Uncertain status cannot satisfy
active-interruption proof, but no longer blocks exact authorized
original purge. No native effect or drainage established from source.
Old cd29b0ff artifacts superseded and HOLD. D0 guest preflight:
native ARM64 interactive current-user session, 3 installed SAPI
voices, PowerShell7 absent; actual endpoint/Chromium/dependencies,
coexistence and independent emergency-stop readiness still required.
W1-WINDOWS must qualify existing Windows PowerShell5.1 no-build
runner with independent expected hashes, no install. Do not execute
until D0 exact bytes/runner/slot approval. First case completion
only; interruption after reviewed completion; native x64 separate.
Private evidence and virtual/physical distinctions retained.

Linux e446e11f/290a90a4 corrected isolated overlay source accepted by
W3 for normal operator review only. W2 still sees negative health
handled after output.poll in exact preview_host.rs; definitive
negative or lost proof must block any new invocation before service,
while allowing exact invoked original cancellation/receipt/drain.
Retained Busy is not renewed health. witness.released under wire mutex
requires bounded nonreentrant actual independent evidence or equivalent
outside-lock exact revalidation. Native owner correction and ordinary
operator authorization pending. No new common API, denied operation
retry, platform execution, production activation or release.

## Tenth checkpoint — PS5.1 reseals and platform owner review

D0 binding issue6 comment7477316759. Ninth3d788583 exact
CI47782782934 all8 enabled green, OpenSpec47782795508 green.
Integrated ninth into isolated W2 merge6298ad01. Tenth33f087fb
CI47787549606 seven non-audit jobs green incl Windows and stress,
RustSec146521429234 failed; OpenSpec47787563679 green. W1-HOST
reported new serde_json advisory, D0 owns minimal lock remediation.
No tenth adoption, independent lock edit, ignore or weakened gate.
398e12eb isolated CI47784281693 green, scoped startup drain accepted
by D0; prior fa2b4ef6 failure preserved.

Independently downloaded both actual PS5.1 reseals from exact
bb77d146 workflow47785008823, checked CRC and five expected members,
original artifact IDs/digests, manifest reader8490956f/common
f1d3f8ab, exact reader executable SHA256 and native PE32+ machine,
lock and four original source fixtures, exact runner and runbook
from bb77d146 tree, receipt hashes and seven distinct expected
case classifications per native architecture. No reader or runner
execution. Removed only own temporary staging files.
ARM64 artifact16044301232 archive5896126 bytes SHA256
c19870a93edfd7d84c2c09f468c4e891c364937117fae05e0ade95a913bc3218
receipt ec7d3118b0c5eff951a52f6f7861b9af29509a96bd20f78362896cf9dd0a3850
native PowerShell5.1.26100.9974.
x64 artifact16044570707 archive6204966 bytes SHA256
b762da44f1302e5245c04b0ba4de6e485e00e755b866e86c36854463d30cb69a
receipt d30b858740462d715339adaed5794cfce972c5cdceeb8b33f17431381626becb
native PowerShell5.1.26100.33822.
Both runner SHA256
d8205439a4965b5414f75fe2417c5672a80c2bd21c60309aa79b89a4b94acdb1.
Reader hashes unchanged from ninth record. Seven benign cases:
completion/interruption process-only, nonzero, residual fixture,
wrong digest, unauthorized, 90s deadline/owned kill. No actual
native speech evidence. D0 preflight confirms Chrome absent,
Edge installed; all Chrome-only artifacts HOLD. Explicit Edge
fixture selector/actual original native qualification and new
sealed artifact from owners required. No SAPI token-to-MMDevice
or acoustic inference. Benign owned child kill4ms only preflight;
actual reader original independent handle and console stop required.

Linux11c3299b source ACCEPT for health-before-dispatch and
outside-lock release witness: definitive negative incl retained
negative on ledger Busy independently faults/disarms original;
allow_new false on Busy, negative, retirement. Original invoked
operation cancellation/receipts still serviced. Positive exact
release witness retained across Busy, wire.finish checks original
tag/terminal/no outstanding reply. Concrete independent selected
witness and actual execution unestablished. Incomplete overlay
HOLD pending W3 exact original content-call fence/Arc/extraction
and ordinary operator approval. Mac e4b309d4 source ACCEPT scoped
idle close: exact main-thread TLS Arc identity and native can_close
with every original retained slot empty, delegate absent and not
speaking/paused; unresolved owner preserved on failed close.
No actual Apple SDK/native qualification or publication approval.
No founder access, production activation, release or new budget.

## Eleventh common security fix and Edge artifact review

D0 binding issue6 comment7485192335; exact06ed1667 combined
CI47842244996 all8 enabled PASS (optional soak skipped), OpenSpec
47842260678 PASS. Tenth->eleventh only serde_json1.0.154->1.0.157
and checksum, no dependency-edge/ignore change. Fixed lock SHA256
cba6a445eacd366e3a7139f7c1479c89168398c51a985ab66f7b205e11ae5dc0.
Integrated isolated W2 merge d4eef747; core/runtime/lock identical
to exact common. Separate native text47842275225 ARM64 failed
Independent Unicode text and review effects, x64 passed; preserve
W3-TEXT/D0 failure, no pass transfer from common. No local build.

Independently verified actual historical Edge45cd7957 archives
47805412741, exact six members/CRC/manifest/lock/fixture/runner/
native PE32+ and executable SHA256, actual browser log and seven
PS5.1 wrapper cases each. Both have old vulnerable lock: HOLD,
historical scoped evidence only. Original partial-root1086 failure
47804005951 preserved, no audio or actual reader run.
ARM64 artifact16053798662 archive5912683 bytes SHA256
4115609d68aa5b5164b3c6dbacdfc6ead48eb75d700bb88ef3e3212ca9eab6dd
exe14650880 SHA256
4590bba96913f3ccbe0027a5a757f4388e720187fe4a770e37d1c28bcdae0850
browser611b42ac92ca99a157d0a7c1c835530e044dace17a389cf5aa4a5fbc67ad22c0
wrapper3967ba464c2389dc09f21b2c317cb38b319f7bef3d7cb494a500c6848eef83e1.
Native AA64 small root3, large1086->5000 samples6, nodes10001,
source4800046 bytes, windows5000/pages20002/peak1235457,
elapsed214353694us, two tests pass.
x64 artifact16053782214 archive6218572 bytes SHA256
9fe31f288273f0ac44dff6a7e09d7731c50d1e8decad5461810c968cdcb72e5b
exe16637952 SHA256
4cc035e2aa6a66db6d9279dab60eb16c5879b253ad92b5571528f2a55701178a
browser3d5ddb6d5fa7bbaf83a72d67a856c5978f452338cadd1a3bf112284801e336c8
wrapperecc961f8bce479ef152914c4efc931e79670ab02d84468cb2ab2b43f6501bb27.
Native8664 small root3, large1086->5000 samples7, nodes10001,
source4800045 bytes/windows5000/pages20002/peak1235457,
elapsed179617774us, two tests pass. Shared historical runner
4f85ceb2cc7377837988d7d9e5116edaee8f15284377b6e65c2f860e367609c8.
No execution/transfer. Removed only own temporary archive/exe.

D0 secure Windows edb7140469d0a0e35c5e4cfc7e0e42f49b2e218e
exact parent06ed1667, fixed lock hash matches. Old->new eight
common files plus isolated artifact workflow only. Native Windows
and xa11y source, Edge fixture and no-build runner unchanged.
Run47879841560 exact RustSec audit PASS; both patched common
parent/lock pre-build checks PASS, native jobs still building at
inspection. Preserve actual Edge 5000/native refetch and wrapper
gates, no historical pass transfer. New exact archive/executable/
receipt hashes required before D0 exclusive completion slot.
Independent actual render endpoint and actual reader original
handle/console stop readiness still required. No native x64 credit
from ARM guest. No founder access or old artifact execution.

Mac70893054 native unused-startup regression source accepted:
actual original registered port empty accounting/no active tag,
same original TLS Arc/native can_close, deliberate Drop, original
lifetime retired/old TLS access Stale and empty W2 accounting.
Exactly one UnusedSelectedClosed receipt plus distinctive controlled
attach refusal, no command/pending. Not proof of playback,
positive health, whole-host or unresolved backing drainage.
Apple SDK native run unestablished, prior publication restriction
preserved. Future exact artifact must use patched lock; no alternate
transfer. Linux11c3299b source acceptance unchanged; final patched
overlay, original content-call fence/Arc/operator and actual
independent selected-route/drain proof remain prerequisites.
Old vulnerable overlay not run. No new W2 implementation defect
demonstrated. D0/W1/W3/W5 coordination, 5.1GiB disk observed,
no heavy build, no unrelated cleanup, activation or release.

## Twelfth: secure Edge receipts and mandatory startup finalization

D0 issue6 comment7490953817 accepts security-fixed06ed1667
for isolated native development only. Independently downloaded
actual secure edb71404 artifacts47879841560. Verified exact archive
CRC/six members, manifest source/common/audit/lock and actual
native PE32+ executable digest, source fixture/runner/runbook
hashes, actual Edge receipt and seven benign PS5.1 classifications.
ARM64 artifact16088367581 archive5924618 bytes SHA256
9a40e4755f6f86e8fb3144277b42c632ed86e30c638ccf8947f461ae5ac0b4e2
exe14689792 SHA256
49126613e6e0a423840dfc51b7d18fd227478ce7295e6862969039f3c7387fb6
browser329aa39965905ffd95e4700bbcb4b088a237a72874b6e0d2de4e333d42b482ef
wrapper48a3f49d0afb75173e5380a1f0028482a3d9fa2fc6a54d936d804c08991cb197.
x64 artifact16086319267 archive6236236 bytes SHA256
f035ab9c234487208f9b069975cd8ff78e353ead3b0e13ba998da8d66d0e3fe2
exe16695808 SHA256
95139209944aec18f82793549a0ba6924419026e63767a1ad031e1558e55ad1d
browser27f144464ad183f4eef18ced291380575ded754542395ccf68823c3f73069e24
wrapper2d250c618e6aaeb18f7aad80649a758b0061c09e8d6890a38b7b41440570e383.
Exact patched lock cba6a445eacd366e3a7139f7c1479c89168398c51a985ab66f7b205e11ae5dc0.
Same runner4f85ceb2cc7377837988d7d9e5116edaee8f15284377b6e65c2f860e367609c8.
Actual native Edge small and large 2/0/0 per arch; readiness ARM
2170->5000 samples4, x64 1086->5000 samples8; both nodes10001,
source4800045 bytes, windows5000, pages20002, peak cache1235457.
Elapsed243919985/171998653us, not first audible latency. Separate
bf48f698/47880159829 small handoff both green. No speech executable
execution. Secure artifacts superseded for founder use, HOLD.
Removed only own temporary files.

6295b663 independent source and actual47881805586 logs: original
worker preflight stop, early Drop, sticky worker failure, actual
2s timeout retained handle, pre-revoked browser refusal, five
passed each x64/ARM64 (2.01s). Source owns original worker/start
before any early return, closes sender and attempts one bounded
join, sticky failure/unestablished on timeout; no inferred drain
from Drop or handle reap. Explicit stop checks before browser
launch/readiness/root pin/selected output/host acquisition;
already invoked native calls may outlive timeout. Original pinned
provider identity remains for cleanup. No wider deadline, oracle,
new authority or atomic native cancellation claim. Source and
benign native-thread scope accepted; independent actual original
owner stop and physical playback/drain remain required.
Final1e693f8643b11be62dc82538fbdd44097bb24187 direct parent06ed1667,
same patched lock; native platform/core/runtime/xa11y byte
identical to6295b663. Workflow47884188638 RustSec PASS at review,
native build/gates in progress. Exact startup5, Edge2, wrapper7
gates and startup receipt hash included. New sealed exact artifacts
required before D0 exclusive completion-only slot; do not use
old secure edb71404 bytes. No endpoint retry on hosted.

Linux f7584419 exact preview_host/output/ssip_wire identical
to prior reviewed11c3299b. Rechecked negative health disarm/fault
before poll, no new dispatch on Busy/negative/retirement; original
cancel/terminal retained. Actual external release witness outside
wire mutex, exact result retained through Busy and wire.finish
checks original identity/terminal/reply drain. Scope source ACCEPT,
actual concrete witness unqualified. W3 reviews patched seven-file
overlay and registry provenance; normal authorized compile/audit
and six supervisor cases required. No denied execution or bypass.
Native text harness dca81f36 exact component47880389477 completed
seven enabled green, stress and soak skipped, native47880382300
green. D0 owns merge and prior ARM failure record. Mac patched
source-only candidate remains no actual native compile/run.
No independently demonstrated shared W2 defect remaining.
No founder access, production activation, main merge, audit/oracle
relaxation or heavy local build.

## Thirteenth: final x64 verified; ARM64 original traversal failure

D0 issue6 comments7491291578/7491322351: runtime06ed1667
unchanged. Qualification-only dca81f36 accepted, both native text
66/66 (132 total), component seven enabled green and OpenSpec
green; historical ARM text failure preserved. Linux final patched
f7584419 source accepted by D0/W2/W3 for normal operator approval
only; execution remains unauthorized. Mac patched44ed4ac6 remains
source-only, normal publication restriction preserved.

Exact final Windows1e693f86 workflow47884188638: audit PASS,
x64 PASS, ARM64 FAIL. Independently downloaded failure archive
16086684983,1940 bytes SHA256
f2555d5510c893aa23b2ba4e197666210b21bc2a3e19bb4bba04b3543951fd65.
CRC and both exact members verified:
startup e86e57993623364b7fff46ecf7a437b7dfd0d971009327ff886a58db8db25d86
5/0/0 in2.01s;
Edge591f2ba5d01813d4b132eb0a3f43b27102cbea636f448a8310650a2745c629ab.
Small root3 in22 samples, nodes7/fields4/105 bytes/pages14,
148878us; large complete root1085->5000 in7 samples, then generic
EventSource("Stale") at acknowledged.rs1383, 1/1 fail in18.82s.
No final structural completion marker, no ARM sealed executable.
This is not earlier partial-root failure or actual speech failure.
NoSpeech/AcknowledgedSource synchronous start/NeverStartHook,
no W2 dispatch or shared reading startup owner in failed test.
New pre-pin stop predicate always true in ordinary fixture;
acknowledged_walk unchanged. No evidence of startup correction
causality. C1 original lease250ms renewed at page boundaries;
metadata/native current/credit checks and native page/assembly
can consume that interval. Lease Option collapses absent/expired/
contended; exact browser/render/root/credit can also refuse.
Generic Stale loses phase and cause. W2 recommended first-failure
only content-free diagnostic in existing actual predicates and
phase boundaries, original accepted counts, elapsed since last
same-generation publish, first exact failed authority/identity/
credit result, no extra native call or post-unwind inference.
Do not renew expired authority, replay an invoked acquisition,
weaken fence or increase deadline. W1-WINDOWS/W3 own exact
instrumentation and correction. W1-HOST independent review agrees.
Root cause remains unestablished. Issue6 comment7491520554.

Exact final x64 artifact16088623167 independently verified:
archive6233646 bytes SHA256
133b857a1192cbd7bd439cf8f518931a75b2fb746a971d88e94bd53aad47fa77
exe16686592 bytes SHA256
068ae8caff1c0028fc10b5db6ad1c3ae22ad8343f1d2d87200c4766feb7e4aa2
native PE32+8664, exact seven members/CRC/source/common/fixed lock/
source fixtures/runner and runbook. Actual receipts:
Edge87977cd840c09e415b8201a242b7e33abc88664a2d414ca726d5f9c72368c3b5
startup8704f1eee5299fad791a543e65d2a8c407b63855416de1036b3382c66be35bc0
wrapper7b9ebcb54d9e54dca872c1a17f0b1278cec604d9f0b5c2b18eca95ff182deb09.
Complete native large root1086->5000 samples6, nodes10001,
fields5001, bytes4800045, windows5000/pages20002, peak1235457,
110141235us; Edge2/0/0, startup5/0/0, all seven benign wrapper
classifications pass. Accepted x64 byte/browser/startup/wrapper
scope only. No actual audio, native ARM emulation credit or
founder authorization. Both overall guest gates HOLD. Removed
only own temporary staging files. No historical superseded
artifact execution, source churn, founder access or local build.

## Fourteenth: authority diagnostics and separated experimental scope

D0 issue6 comment7491967712. Exact diagnostic f1201726
run47887685972 audit and both native jobs pass. W2 independently
downloaded both actual private log archives, CRC and exact two
members verified. ARM64 artifact16090308252 3100 bytes SHA256
7f0165988ff71c410fd1c44c44f97a9ad0fc43c5cef3b5713bdf467621b193ff
Edge6e3c8a3dbb54c24049a1e8821561d27326c717f783ddcd52ee94ffc28db699d4
startupbf977c5d4088fbee322a8d183c661d13319973d3dce5bdaa85dc75c9cf2e4e77.
x64 artifact16090557359 3098 bytes SHA256
c9401b53496c9ae1b91e1e15d54dee856819a267ba7154ee14aa66281117e71d
Edgec84bdec393a30539662b0642c99ade685c54d6094d4bc94e877aacee4464ecbf
startup19efaaef21e21d172a0d8c89ad79ede6343844322483ca7ee619d02e4fb311c5.
Actual native machine43620/34404, small and full large readiness,
5000 root first1086 samples6/8, nodes10001, fields5001,
bytes4800045, windows5000, pages20002, peak1235457,
elapsed228499058/146356810us. Each startup5/0/0 and Edge2/0/0.
No refusal reproduced and no sealed executable. Preserve earlier
ARM failure and unestablished root cause. Source ACCEPT diagnostic
scope, unchanged authority predicates/order, first observed negative
and phase labels, post-failure local snapshot explicitly separate;
no additional native provider queries, deadline or budget change.
Initial publish/register/begin/directory setup before report closure
can still return generic Stale. Last positive expiry can belong to
preceding lease. No claim of exhaustive diagnostics or causal fix.
No further speculative changes absent actual evidence.

Seal41e4e6bb8212d2099314505551d050efb83813a7 exact direct parent
06ed1667; diff from f1201726 only workflow branch selector.
Exact47892240555 audit PASS at inspection, native jobs pending.
Original full 5000 gate unchanged, startup5/Edge2/PS5.1 wrapper7
and exact new seal required; no reuse of previous artifact.
D0 separately allows consideration of private three-paragraph
completion-only experimental candidate IF full gate fails.
This must be a separate manifest/scope and runner refusing
interruption before launch, fixed original synthetic small fixture,
actual original refetch/End/charge baseline, startup5/audit,
qualified wrapper and no ordinary interception. Do not relabel
existing completion/interruption runner as enforcing narrower scope.
No substitution for failed large-doc gate, no release/product
acceptance, no inferred native audio or physical stop/drain.
D0 must independently confirm actual selected MMDevice/ISpAudio,
live console/handle stop, coexistence and recovery. W2/W5 exact
source/bytes/receipt review before any authorized slot.
Linux and Mac external normal operator approval remains unavailable
or pending; no alternate transfer/execution or more source churn.
No founder access, common repin, heavy build or production change.

## Fifteenth: final ARM64 seal accepted and x64 first-fault diagnosis

D0 issue6 comment7492897356 and founder amendment7493776065.
Exact41e4e6bb/47892240555 audit PASS, ARM64 PASS, x64 FAIL.
Independently downloaded final ARM64 artifact16094120583:
archive5925655 SHA256
931e697f4b14e7d133e4b18fb2105d2609ad12c4b115d6ed51f6b2321067eab2
exe14685696 SHA256
86e0ebc27fe84b5832af33724f32600d1107a75d8f367c45d7b80f0859f591c4.
Exact seven members/CRC, streaming native PE32+ AA64, source,
common06ed1667, patched lock, all four fixture source hashes,
runner and runbook verified against tree. Startup receipt
ed87a40f2c534a7359e6d399f54f3bf2389b11c0c84b3440e00ce60d499503b3
5/5; Edge5a00b62d0a7bacf98a6880c0ef35860b623e232673b7073c752dc7d65ff2da9c
2/2, native root1086->5000 in3 samples,10001 nodes,5001 fields,
4800045 bytes,5000 windows,20002 pages,1235457 peak,246315260us.
Wrapper6296b5133db155f6d88e0d85b26e2ec473105fffdce1aba3e30cc80a07f5353e
all seven distinct benign PS5.1 classifications PASS.
Runner4f85ceb2cc7377837988d7d9e5116edaee8f15284377b6e65c2f860e367609c8.
ACCEPT build/document/wrapper scope only; actual reader never run.
No new ARM build/smaller separate artifact required. Full product
large-document reliability still HOLD. Founder permits direct
platform-agent test access, coordinated exclusive slot. W1-WINDOWS
claimed first reserved benign stop slot; W2 remains independent
reviewer, no concurrent device access. Previous remote Ctrl+C ping
test failed; no verified remote cooperative console route, requires
actual operator at dedicated Windows console and independent owned
handle/selected endpoint readiness. Completion only after safe
preflight; interruption separately approved. No forced process
termination as drain, no superseded artifact, install or local build.

Actual x64 failure artifact16091333964 2105 bytes SHA256
8a9f99e840a64643fd8e3b2a10876d5b6262c17fc3e419333ad2da29be04e249,
CRC/two logs verified. Startup20c282a035de39271276dde51dce0ba800e6cad2b8c644921e72c4bb98fe5d66
5/5; Edge9535e81d411da1757c9ab887d232052a8aa8a6c051f2bacd6c5abbfdf99c5a67
small pass, full root5000 then original-ticket negative at pages1415,
nodes709,fields355, closed sink, epoch mismatch, last expired,
459751us since renewal; native prepare Stale at459961us.
NativeObservationLifetime private stop=false and no transitions in
this fixture; closed ingress retires ticket. Existing supervisor
started before synchronous EventSource.start samples every100ms,
250ms lease expiry can fault and advance epoch. Strong plausible
mechanism, not established winning boundary. LiveState::publish
refuses expiry under actual writer, no stale revival. Existing
fault_bounded emits first winner after atomic failed swap, epoch
advance and callback. b01f8a70 exact test-only logging Once plus
x64 diagnostic workflow, no new shared authority/lock/native call,
restricted RUST_LOG=off,okur_runtime::events=error. Source ACCEPT
scoped, run47905623683 pending. Green result alone not causal fix;
expected final DocumentRetired distinct from premature fault.
No increased lease/deadline or replay.

Controlled381c0d81 actual archives16094051016/16092417267 verified
CRC/digest and logs0f17f6912644849ee385de0f84848dc872ee738c7c263fdef6aca19573b6f0e6/
527aadad10f0ee81b045e308652d164efb103b27c009ccef201b7ec0d4b59d60:
each4/0/0, cancelled credit/origin, expired lease251654/251129us,
nonexpired writer Busy7022/4031us; original bound, zero accepted
pages, native owner drained, ledger baseline, no replay.
W3 fd8baf66 archive16093381466 verified, log
da88c219df9220709782f05a00b2b0c4ee03f35ea4e74f749eda91a2ec4a6970,
1/0/0 actual acquire-entry expiry250627us, untouched destination,
native owner/cache/ingress baseline. All nine controls first refusal
sink open/epoch matched, unlike actual x64 retirement. Scope
accepted, not historical failure reproduced or corrected.
Removed only own temporary archives/exe. Mac/Linux authorization
external; no new shared defect, common pin, heavy build or activation.
