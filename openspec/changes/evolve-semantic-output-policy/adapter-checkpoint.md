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
