# C1 final implementation and acceptance review for D0

Review baseline: 16b37a930184b8a40fdb3baeb61368b8bc3699cc (independent
chief review: 97 runtime tests passed, zero failed, one ignored).
C0 base: cea495c8e0d42f07c09f27cb0b7d9a5c19b53589.
Branch: openspec/semantic-runtime-admission-impl.
This record documents implementation, limitations and open evidence
gates. No acceptance checkbox is closed and no OpenSpec archive/merge.

Dedicated W1 interface reference:
docs/allaloud/architecture/w1-command-runtime-handoff.md.

## Lifecycle audit and final corrections

1. Capture: original generation, session/provider/source and revision;
   native resolver independently acquires current state and classifies
   protection before content. C1 cannot enforce pre-acquisition native
   privacy or trust an adapter's claim as proof.
2. Admission: bounded count/retained bytes, source preflight, scope
   and original generation revalidation. Mouse-only adjacent same-source
   coalescing, no global ordering of provider clocks. Fault control
   separate from queue. Registry insertion of owner/request occurs
   inside short logical lifecycle validation fence, no native call.
3. Dequeue: revalidate epoch, generation, health, both context anchors.
   Single consumer preflights BOTH reduction watermarks before mutation.
   Source publication only increases offered while lifecycle stays
   stable. If one pair member is current and the other stale, fault the
   stream with independent recovery and do not consume the current
   member's reduction watermark. Both stale is ordinary stale discard.
   Missing pair source is fault; no speculative correlation.
4. Engine acquisition: original ticket/epoch validated again after
   engine lock. New logical reduction gate is a short lifecycle read
   fence plus atomic Idle -> Active. No lifecycle lock remains held
   while legacy engine executes or calls external ports. Normal
   changed authority while Active atomically retires that session,
   disarms and faults, not a partially mutated engine reused under
   new authority. Same-group renewal is allowed. Protected/stop
   independently close authority. Invalidations that win before
   entry prevent mutation; an already-entered engine call is NOT
   transactional and cannot be rolled back. Test barriers demonstrate
   both orders with actual engine and synthetic output. The overlap
   policy is intentionally conservative and needs native availability
   testing; no claim of atomic mutation or uninterrupted operation.
5. Off-engine page refresh/rebuild/parts preserve original typed
   generation and compatibility epoch at installation; build permits
   remain bounded. A typed idle tick cannot use a new generation
   before a corresponding committed typed reduction. Untagged marks
   are not accepted after typed activation. Legacy paths are preserved
   for compatibility; do not mix them with active typed interception
   and assert safety. Pending legacy state and page/cache memory are
   not transactional. Native command consumption still W1-owned.
6. Presentation: proven pair retains state-only live-region update
   plus notification history/rules/urgency. Typed engine entry bypasses
   legacy typed-character and atomic-region/focus heuristic echo
   suppression. Independent typed alerts speak their full content,
   not a delta of a previous independent alert. Historical
   handle_accessibility_event unchanged in behavior, including
   historical heuristic fixtures. No new inference by text or time.
7. Output: C1 suppresses return of a retired logical transaction and
   skips typed content debug/console emission. It cannot retract
   direct legacy speech/native effects. W2 must enforce session,
   scope/generation, output epoch, utterance/settings/route identity
   at enqueue/dispatch and tagged callbacks, independent stop,
   stale deferred work cancellation and acoustic qualification.
   See W1 handoff section 5 for exact integration requirements.

## Recovery/resource audit

| Boundary | Shared evidence/protection | Remaining obligation |
| --- | --- | --- |
| Protected/unknown focus, permission loss | Content-free invalidation, scope/sensitivity validation, independent queue fault, no typed protected payload admission; deterministic protected transition during reducer | Real secure fields/desktop, native classification before acquisition, no leakage in native logs |
| Emergency disarm | Independent atomic retirement and host health/exit callback, no engine or blocking ledger lock needed; in-flight reducer barrier | W1 owned key pairing, reserved emergency gesture, external stop and physical 250 ms budget; W2 audio stop |
| Provider retirement | No ID reuse, last loss terminal, surviving lease not extended, owner drop retires before ledger wait; conflicting reduction quarantines | Actual native provider restart, handles/thread affinity, resynchronization |
| Outstanding requests | 16/provider; 4 MiB/provider, 32 MiB/session; entry charge held until consumed terminal AND return; monotonic request IDs | Native payload/continuation registry, budget enforcement before acquisition, bounded delivery |
| Stalled native workers | Deadline logical, no early reclaim, supervisor faults overdue/poisoned ledger; no respawn | OS hang recovery, native isolation, physical deadline/teardown |
| Terminal uniqueness and late completion | Single structural drain, cancellation wins, bounded final query/action fences, verified action post-state; late facts dropped; no retry | Command terminal ledger and final consumer scope/side-effect fence; OS action may already have happened |
| Event reservations | 256/4 MiB, nested accounting, RAII release at dequeue/drop, one charged paired slot, independent critical fault | Pre-ingress and downstream memory limits, actual RSS on native workloads |
| Bounded bookkeeping | Active providers 8, identities/owner lanes 64, sources 256, one weak mouse tail, no speculative join cache, four page-build permits | Native handle registry, region/cache bounds outside ingress, W1 command lane and W2 output queues |
| Repeated startup/shutdown | Retire before worker stop on failed startup/normal exit; idempotent shutdown; 32 synthetic sessions with stale previous ticket rejection and zero drained bytes; existing host exit tests | Repeated real macOS/Windows start/stop, native cleanup/permission/hook pair restoration |

## Deterministic and local evidence

New barrier fixtures: lifecycle winning before entry prevents actual
engine reduction/output; changed foreground, emergency and protected
transition after entry complete without engine lock wait, retire the
session, and prevent subsequent reduction. An entered legacy engine
call still submits synthetic speech in the negative case, explicitly
demonstrating W2 boundary. Same-generation heartbeat during active
reduction succeeds without a fault. Paired reduction tests inject
either source watermark already consumed after admission/before
dequeue, verify the other stays unconsumed, fault count one and
reservation release. Separate startup/shutdown test exercises 32
sessions. Core scoped tests preserve independent same-character and
repeated multiline alerts and equal-text focus after atomic region;
old legacy echo fixtures still pass.

Local pinned rustc: built changed okur-core rlib against exact C0
dependency fingerprints and identical generated message catalog
(SHA256 15d45a7579a82cf2ffdda6b4f8d0698e6887583f83ceddc1879abfc9dec6454b);
rebuilt runtime and core unit-test binaries from changed source, not
the C0 core binary. 102 runtime tests passed / 0 failed / 1 ignored
(30-minute soak), 783 core tests passed / 0 failed / 3 ignored.
Strict targeted Clippy for both tests passed (warnings,
indexing_slicing, string_slice denied); rustfmt, diff check, 29/29
OpenSpec and architecture reconciliation passed. The first combined
core-test/lint remote command timed out after core tests passed;
independent lint rerun passed. No new Cargo dependency downloads.
No full local native workspace (GTK4 dev dependency absent; low disk);
full corpus needs fresh CI rather than reusing old C0 corpus binary.

Fresh local 1000-round mixed compatibility ingress test (changed core):
320,000 mouse offers; 224,000 delivered and 96,000 intentionally shed;
16,000 focus events delivered exactly in order; 1,000 retired page
results rejected and 1,000 current page results delivered; zero faults;
queue high-water 242/256; retained charge high-water 542,678 bytes;
zero charged bytes and zero queue depth after each drain; elapsed
2.329898598 s; queue wait histogram upper p50/p95/p99
1023/8191/16383 us; child process max RSS 11,868 KiB measured via
Python getrusage(RUSAGE_CHILDREN) (GNU time absent on server).
Debug/synthetic local measurement only, not a latency SLA or native
measurement. Older local run had different timing; server load
varies. Extended soak test now also asserts per-round charge release
and reports retained high-water and page counts.

## GitHub evidence ledger

### Reviewed baseline — completed

CI run 47214079090, exact SHA
16b37a930184b8a40fdb3baeb61368b8bc3699cc: SUCCESS, all eight
jobs including optional soak. Baseline OpenSpec run 47214084970:
SUCCESS. Earlier full checkpoints 63dcee2f and ba8433e8 also passed
all seven standard CI jobs. No trace, divergence allowance or reference
data changes in this review.

- Ubuntu portable: success, 1,427 passed / 0 failed / 9 ignored
  across the reported test binaries and doctests, including core 781,
  runtime 97 and historical corpus 64 passed. This aggregate is
  the sum of the Ubuntu job's nonzero test-result lines.
- Windows workspace/gate/clippy/tests: success; macOS portable:
  success; macOS native workspace check: success; Linux native
  workspace check, RustSec and format/reference: success.
- Controlled synthetic ingress soak, job 144638823906:
  started 2026-12-03T22:07:53Z, finished 22:40:01Z, SUCCESS.

Actual completed soak output (2026-12-03T22:39:58.4840802Z):

    mixed ingress: elapsed=1800.016449642s rounds=84673 critical=1354768 mouse_delivered=18966752 mouse_shed=8128608 max_depth=242 queue_wait_us_upper_p50/p95/p99=127/127/127

Test result: 1 passed, 0 failed, 0 ignored, 97 filtered out;
finished in 1800.02s. GNU time: user 15.41 s, system 1.13 s,
wall clock 30:00.09, maximum resident set size 52,968 KiB,
exit status 0. 27,095,360 total mouse offers (delivered + shed).
Per-round asserted ordering: 16 essential focus events in
sequence, one retired page discarded, one current page delivered,
queue empty after drain; therefore 84,673 retired pages and
84,673 current pages, zero observed essential ordering failures
and zero faults. Queue high-water 242/256. The test is a controlled
legacy-compatible mixed ingress synthetic workload; typed source,
pair and lifecycle tests are separate. No per-round retained-byte
logging or RSS time series in this baseline soak; GNU time's peak
covers the measured Cargo test command, not just the runtime in
isolation. The corrected soak adds retained-byte release checks
and peak charged bytes, without changing the workload.

Source: https://github.com/AllAloud/allaloud/actions/runs/47214079090/job/144638823906

### Corrected production source — all automated gates completed

Final implementation commit:
ac28210b147f4567906691b49921ba8010dccf70.
Dedicated handoff's Rust examples independently compiled as one
metadata-only crate against newly compiled corrected okur-core
and okur-runtime rlibs; all examples type-check.

Full CI including extended soak:
https://github.com/AllAloud/allaloud/actions/runs/47219580284
(exact SHA ac28210b): SUCCESS, all eight jobs. Corrected OpenSpec
CI 47219584793: SUCCESS:
https://github.com/AllAloud/allaloud/actions/runs/47219584793

| Job | Result | Tests passed / failed / ignored |
| --- | --- | --- |
| Windows workspace, source gates, strict Clippy | success | 1988 / 0 / 204 |
| macOS portable and historical replay | success | 1434 / 0 / 9 |
| Ubuntu portable and historical replay | success | 1434 / 0 / 9 |
| macOS experimental native workspace check | success | compile check |
| Ubuntu experimental native workspace check | success | compile check |
| Format and reference data | success | integrity gate |
| RustSec | success | advisory gate |
| Controlled synthetic ingress soak | success | 1 / 0 / 0 |
| Separate OpenSpec validation | success | validation gate |

Counts are sums of completed cargo test-result lines (including
doctests) in the respective jobs, not distinct tests across OSes.
The Windows ignored set includes native/interactive tests; it is
not evidence that they were physically exercised. In each of the
three test jobs, core 783/0/3, runtime 102/0/1 and corpus 64/0/0
passed. The 30-minute runtime test ignored in the normal suite
passed independently in the soak job.

Historical replay checks (JAWS/IA2, AT-SPI, Linux live/replay, buffer
invariants and written divergence inventory) passed on all three
platforms. Compared against the actual unchanged committed JSON
baselines; parity::check_baseline requires exact regenerated
baseline equality (normalizing CRLF). C0-to-final production diff
contains no corpus files. IA2 speech-history baseline 12,818/13,414;
AT-SPI 12,549/13,414; each 392 accepted divergences and zero scenario
errors. No new divergence allowance or regenerated baseline.
These are existing parity metrics, not new acoustic measurements.

### Final corrected 30-minute soak evidence

Job 144658523346 started 2026-12-03T22:40:03Z, completed
23:12:35Z. SUCCESS. Actual completed log (23:12:33.9832614Z):

    mixed ingress: elapsed=1800.000174518s rounds=84333 critical=1349328 mouse_delivered=18890592 mouse_shed=8095968 max_depth=242 retained_bytes_peak=542710 stale_pages_discarded=84333 current_pages_delivered=84333 queue_wait_us_upper_p50/p95/p99=255/255/255

Test result: 1 passed, 0 failed, 0 ignored, 102 filtered out;
finished in 1800.00s. GNU time: user 22.72 s, system 1.61 s,
wall clock 30:00.12, maximum resident set size 52,584 KiB,
exit status 0.

| Metric | Reviewed baseline 16b37a93 | Corrected ac28210b |
| --- | ---: | ---: |
| Measured seconds | 1800.016449642 | 1800.000174518 |
| Completed rounds | 84673 | 84333 |
| Mouse offers | 27095360 | 26986560 |
| Mouse delivered | 18966752 | 18890592 |
| Mouse intentionally shed | 8128608 | 8095968 |
| Essential focus events in order | 1354768 | 1349328 |
| Retired pages discarded | 84673 | 84333 |
| Current pages delivered | 84673 | 84333 |
| Queue high-water / capacity | 242/256 | 242/256 |
| Retained charged bytes peak | not logged | 542710 |
| Retained charged bytes after every drain | not asserted | 0 |
| Queue wait histogram upper p50/p95/p99 (us) | 127/127/127 | 255/255/255 |
| GNU time peak RSS (KiB) | 52968 | 52584 |
| Faults / ordering failures / test failures | 0/0/0 | 0/0/0 |

Both runs used the same controlled compatibility-ingress workload:
320 mouse offers, 16 essential focus events and two page results
per round, one retired. Final code adds per-round byte-release
assertions. Baseline page counts are derived from the passed
round assertions; final counts are explicitly logged. Final mouse
offer count is delivered + shed. All essential focus events were
verified in sequence; stale page results were not delivered and
current page results followed the focus sequence. Zero fault count
and zero remaining queue depth were asserted. These are bounded
synthetic results, not a native workload benchmark. The coarser
latency histogram landed one bucket higher in the corrected run;
do not claim a latency improvement or a statistically isolated
regression from a single hosted run. Peak RSS is the measured
Cargo test command's maximum, not a memory time series. Typed
arbitration and deterministic races have separate unit fixtures.

Source: https://github.com/AllAloud/allaloud/actions/runs/47219580284/job/144658523346

Final full cross-platform CI, corpus and extended synthetic soak
evidence gates are complete. The later evidence-only commits
change no production code or workload; ac28210b is the exact
source identity under test. D0 must run integrated-candidate
qualification after W1/W2 and native adapters are connected.

## D0 integration and rollback

C1 branch remains independent; start D0 integration from C0-authorized
integration/reconcile-reader-runtime, merge or cherry-pick reviewed C1
range only on dedicated integration branch. Read the interface reference
before connecting W1-COMMAND. Coordinate the host and additive core
engine scoped method changes with W1/W2; no other agent's worktree,
native hook or backend was modified. Keep native acquisition and
positive proof producer owner-thread-local. Do not turn on typed
interception with the legacy hook. Enforce W1 command reservation/commit
and W2 output fence before claiming physical readiness. Run full
portable/corpus regression baseline and native qualification on the
integrated candidate; all previous accepted historical divergence
counts must stay unchanged or be explicitly reviewed by D0. The
conservative in-flight retirement rule needs availability qualification.

If integration regresses, stop typed activation and preserve a known
working legacy reader for human testing. On a disposable clean worktree,
the reviewed C1 baseline is 16b37a930184b8a40fdb3baeb61368b8bc3699cc;
the C0 base is cea495c8e0d42f07c09f27cb0b7d9a5c19b53589. Test the
baseline by checking it out detached, not by resetting a shared branch.
On an integrated branch revert dependent W1/W2 adapter commits first,
then revert the C1 merge with git revert -m 1 <verified merge SHA>
if its first parent is the integration base; for cherry-picks revert
the reviewed C1 commits in reverse dependency order. Never force push
or discard another agent's work. Rebuild and run required CI; verify
physical keyboard restored and no stale native worker remains.
Rollback is versioned/restart-based, not in-process resurrection.

Recommendation: ACCEPT C1 shared implementation and its automated
qualification for D0 integration and W1-COMMAND development. All
assigned source corrections, interface documentation and automated
evidence are complete. HOLD production/native activation acceptance
pending integrated-candidate CI, W1 command ownership, W2 final
output fences, actual native adapters and physical safety/availability
tests. Do not mark physical acceptance checkboxes complete. No archive
and no merge into main. End C1 expansion here.
