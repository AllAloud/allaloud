# W1-ARBITRATION — C1 implementation checkpoint (not accepted)

2026-12-03, aiserver, Linux x86_64 synthetic runtime. Parent
cea495c8e0d42f07c09f27cb0b7d9a5c19b53589, the accepted C0 integration head.
Branch openspec/semantic-runtime-admission-impl; dedicated worktree
/home/debian/worktrees/allaloud-runtime-admission-impl. The implementation
commit in this branch is the subject of this evidence. No native adapter,
native hook, command profile, replay fixture, dependency or core change.

## Implemented interface and migration

- Existing EventSink/DocumentEpoch/watchdog remain the runtime ingress.
  A bounded sink owns a LiveState and request ledger. Legacy adapters retain
  their existing call shapes. Standalone unbounded compatibility is not
  live-qualified.
- The native lifecycle owner obtains live_generation(), independently
  resolves the foreground and calls publish_live_contexts(ticket, contexts).
  Group membership is explicit; numeric identifiers from different providers
  are not evidence of equivalence. The group is bounded to eight active
  providers and 64 provider identities per session. An unchanged snapshot
  renews a 250 ms health lease; changed snapshots advance the generation
  and legacy page epoch. Native health, permission, focus, editability,
  sensitivity and object/text revisions must be independently acquired,
  not copied from an observation. Retirement prevents ID reuse.
- The native owner registers each SourceRef before send_live; the source
  registry is limited to 256. Independent source offer/reducer high-water
  marks reject duplicates and regressions, and count source gaps. No global
  ordering of provider clocks. Admission AND dequeue enforce the supplied
  matching policy and a minimum event-class scope, with extra explicit
  revision/foreground checks. Host rechecks before engine mutation.
- notify_live_lifecycle has structural metadata only and bypasses the ordinary
  queue. It supports protected/unknown focus, permission loss, shutdown,
  provider and document retirement, emergency and worker failures.
  Except for retirement with a healthy remaining provider, unsafe transitions
  fault/disarm the session conservatively. A future W1-COMMAND integration
  must implement safe pass-through/rearm; this checkpoint does not implement
  that input policy. No callback is allowed to take the engine lock.
- The bounded queue retains count capacity and a 4 MiB conservative owned
  payload charge. Exhaustive structural field accounting includes inline
  envelope, string/vector capacity, boxes and nested allocations; map buckets
  and allocator overhead are estimates, not exact allocator RSS. Recursive
  accounting is bounded at depth 128. RAII releases charges on dequeue/drop,
  reject and stale discard. Native acquisition and subsequent engine/speech
  allocations are not covered. Oversized legacy payloads now fault the live
  reader; producer paging and capture limits require native integration.
- Consecutive same-source, same-generation, same-revision, uncorrelated
  scoped mouse positions replace one bounded charged cell; typed Coalesced
  returns the replaced offer ID. A single weak tail retains at most one fixed
  cell allocation outside the charged queued payloads. No focus, selection,
  commands, notifications or live region observations are coalesced. Distinct
  causal IDs and independent equal-text observations are preserved.
- native_broker() shares the session request registry. Use broker.now() or
  deadline_after() for this runtime clock. submit(meta, operation) checks
  bounded budget, scope, operation classification and monotonic request ID.
  The native worker registers its own non-Send/non-Sync NativeOwner (one lane
  per provider, max 64 provider lanes). Up to 16 entries/provider includes
  unconsumed terminal results and still-running calls. The owner independently
  resolves LiveContext, current capability, and authorization before query()
  or action(). The synchronous closure receives a C0 dispatch permit only
  after validation. No native call is made under the ledger lock.
  Query capability allowlist excludes mutations; text mutations require text
  revision. Unclassified provider-specific operations are unsupported.
  Cancellation/deadline/stale scope yields exactly one consumable structural
  terminal record via take_terminal(); a cancelled running slot stays charged
  until the native call returns. No automatic retry and no OS interrupt
  promise. Native receipt does not establish observed effect. This is a
  trusted owner-registration interface, not a security boundary against
  arbitrary Rust callers.
- Legacy events and output policy remain unchanged except queue accounting and
  checked document build generation. Scoped utterance text is not added to
  the host's event-console/debug diagnostic path. Existing engine/synthesizer
  logging is outside this checkpoint; full privacy audit remains open.

## Portable verification

Fresh locked offline Cargo test attempted with a single job, separate target
and 5 GiB free-space guard. Stopped by the 95-second time guard during dependency
compilation; no test results from that invocation. No other agent build
cache was modified. GTK4/Powershell/full workspace native gate not run.

Targeted verification instead compiled the changed runtime test crate with
the pinned rustc using the exact accepted C0 runtime-test fingerprint
(okur-runtime-3f04c0fdc257913b) and matching read-only dependency rlibs
from the C0 worktree. C0 HEAD was verified against the parent. The local
validation helper is /tmp/allaloud-w1-direct.py on aiserver; output binary
target/w1-runtime-direct-tests in this worktree. Clippy-driver used the same
extern artifacts with -D warnings -D clippy::indexing_slicing
-D clippy::string_slice. This is targeted compilation/test/lint, not a full
Cargo workspace build or its Clippy gate.

- Runtime: 80 passed, 0 failed, 1 ignored (existing 30-minute soak).
- Targeted strict lint: PASS.
- Corpus: read-only rerun of accepted C0 corpus test executable
  okur_corpus-a990d5123325723a, 64 passed, 0 failed, 0 ignored. Core and corpus
  source diff against C0 empty. Both reference parity tests, manifest and
  buffer invariants passed. This is unchanged-core reference evidence, not
  proof of live C1 parity or a fresh corpus build.
- cargo fmt --all --check: PASS.
- openspec validate --all --strict: 29/29 PASS.
- validate-reconciliation.py: PASS, 129 canonical capabilities, 331 crosswalk
  rows, zero dangling references, acyclic dependency graph.
- git diff --check: PASS. New modules source macro scan: no prohibited
  unwrap/expect/panic/todo/unimplemented/dbg calls.
- No native platform/BlindBase/real-user qualification.

Synthetic timing, aiserver debug test build, single test thread, one run
(nanoseconds unless noted). Not native latency or reference-machine evidence:

| Scenario | Evidence |
| --- | --- |
| Scoped mouse, 10,000 offers | 9,999 coalesced; one slot charged 2,680 bytes; p50/p95/p99/max 2,917/3,848/3,990/43,144 ns |
| Mouse + two identical-text independent alerts + final mouse | four delivered in order; peak charged 9,926 bytes; zero charge after drain |
| Paused unbounded compatibility consumer | 10,000 accepted; p50/p95/p99 2,194/6,993/9,449 ns |
| Paused bounded consumer | 256 accepted, explicit overflow fault; p50/p95/p99 2,039/2,220/5,605 ns (mostly rejection, not throughput comparison) |
| Mixed ingress, 1,000 rounds | 320,000 mouse offers, 224,000 delivered, 96,000 shed; 16,000 ordered critical focus observations; stale pages discarded; max depth 242; elapsed 807 ms |
| Mixed ingress focus queue wait | histogram upper p50/p95/p99 511/1,023/1,023 us |
| Byte limit | 3 MiB payload admitted, second rejected with fault before 256-slot limit; zero charge after receiver drop |

## Acceptance coverage and remaining gates

- AC-AA-EVT-01: portable saturation/fault, source sequence and scope tests
  pass; platform event ordering and native acquisition limit remain untested.
- AC-AA-EVT-02: distinct identical-text alerts preserved in portable ingress;
  native polite/assertive priority and read-all presentation not verified.
- AC-AA-EVT-03: portable late scope and stale pending request tests pass;
  actual competing hook/selection scenario not run.
- AC-AA-EPOCH: portable old pages, scope changes, protected saturation and
  late query cancellation pass. Full native delayed-action/navigation and
  output commit fencing remain unverified.
- AC-AA-ECHO: no speculative text-based dedup patch. Metadata retains causal
  IDs, but positive proven atomic-pair speech arbitration, chess notation /
  explorer permutations and console recursion fixtures remain open.
- All native/source-specific obligations remain NOT RUN. No acceptance
  checkbox is marked complete. No unsupported feature counts as success.

Known limitations: current provider snapshots and registry authentication
depend on the trusted native owner; no production native adapter calls the
new broker/typed lifecycle yet. The lease uses conservative whole-group
invalidation, including revision changes. A mutation that changes revision
may currently return OutcomeUnknown instead of an observed result until the
owner can supply validated post-state under a dedicated action fence. The
logical dispatch check and OS invocation are not atomic, and a lifecycle
change can race an already-running engine reduction or output commit.
The broker rejects late results; the production command/output lanes need
their own final commit fences. No complete native privacy audit, real
action-effect proof, provider-specific capability mapping, or measured
emergency pass-through guarantee. Request broker fixtures are initial
synthetic coverage, not full race/deadline/action qualification. Exact
allocator memory, native acquisition budget and long-duration soak remain
open.

No D0 acceptance or merge. Do not promote this checkpoint to an integration
gate. Roll back by reverting the implementation commit on its dedicated
branch, or retain the accepted C0 integration head. Native migration is
blocked pending independent review and the remaining gates. Server free
space at end of verification was 6.3 GiB.

## Follow-up checkpoint — dispatch, ordering and native budget hardening

Parent 0804809a45a64096ff073030b67c6cdfe9295efc, same dedicated worktree.
The follow-up commit adds a bounded logical dispatch fence against the
current authoritative context, with a final health/expiry read after
permit creation, without holding a lifecycle lock across native calls.
Terminal success is checked again against deadline and generation while
the ledger is locked; cancellation/stop which already won is not replaced.
Normal host shutdown retires typed authority and outstanding requests.
A contended lease read no longer masquerades as a retired generation in
request reconciliation. Expired leases cannot be renewed in place.

Source publication is serialized per producer with a nonblocking lock;
concurrent critical offers fault explicitly rather than permitting
silent out-of-order delivery. Coalesced mouse offers now consistently
identify the original accepted slot. Unrelated producers retain their
independent ordering.

The broker reserves declared result bytes plus inline ledger entry cost:
4 MiB/provider and 32 MiB/session, in addition to 16 outstanding entries per
provider. The reservation lasts until both native return and terminal
consumption. A sealed measured-facts trait independently checks retained
owned result bytes for supported payload types against declared usage and
request budget; providers cannot override this measurement. This is not
pre-acquisition allocation enforcement or process RSS accounting. Provider
private storage, external result lifetimes, item/depth semantics and
additional payload types still require native adapter qualification.
An overdue running call faults/disarms the session without reclaiming its
slot, and an owner cannot be replaced within its retired incarnation.
The watchdog also detects overdue calls without a new input event.

Verification: targeted pinned-rustc runtime build against unchanged C0
rlibs, 87 passed, 0 failed, one ignored existing soak. Targeted strict
clippy-driver, cargo fmt, OpenSpec strict (29/29), reconciliation and
whitespace checks pass. The combined verification shell exceeded its
30-second wall-clock guard after the tests; lint and specification gates
were then invoked separately. No new full Cargo/workspace or native build.
Core/corpus source remains unchanged.

New fixtures exercise underreported string capacity, aggregate reservation
release, pre-dispatch deadline, shutdown during in-flight query, overdue
call retaining charge, rejection when emergency stop occurs inside the
logical fence, and delayed lease renewal. The mouse stress fixture now
asserts the same accepted slot ID across every replacement.

Causal speech arbitration is deliberately not implemented in this
checkpoint. Review of engine/page.rs and engine/notifications.rs confirms
that live regions and application notifications have different state,
history and rule side effects. Suppressing a whole event solely because
text, timing or even a causal ID matches would lose behavior. A positive
proof plus separate speech-presentation arbitration preserving both
state paths is still required. Action post-state revision advancement,
native acquisition caps, authenticated native dispatch/consent, physical
pass-through, and final speech commit fencing remain open. The logical
dispatch boundary cannot guarantee OS-level atomic effects or revoke
already executing native work. No acceptance checkbox closed.

## Third checkpoint — same-object action completion and proven atomic pair

Parent 839c3c4cdb220c5fbd690e82c8d4c9a62acd2785. The native owner can now
complete a same-object revision-advancing action and retire the pre-action
generation atomically under the portable lifecycle/ledger commit fences.
This path requires the identical session/provider/process/window/root/
document/focus/object and unchanged permission, sensitivity, editability
and health. Nonregressing revisions are mandatory; required revision
evidence may not be omitted. A single active provider is required to
publish a revision change; another active provider requires independent
whole-group resolution. Action completion never renews the health lease.
A cancellation remains terminal even if the action's observed post-state
changes; pending requests for the previous generation become stale.
An overdue returned action faults even if the watchdog did not poll during
its invocation. Inability to publish a changed post-state faults if the
old generation remains active. Native receipts are still not proof.

Narrow positive causal path: NativeOwner::pair_atomic_presentation accepts
two observations only on the owner lane after the adapter has independently
proven one native transition. The two reports must be an atomic identified
live region without extra container label and a matching application
notification, with matching scope/source/object/revision/causal identity,
ordinary sensitivity, identical urgency and content consistency, and
consecutive source sequences. Text and time are consistency checks, not
proof. Rejected pairing returns both original envelopes for ordinary
delivery. A successful pair consumes one queue slot, charges both retained
payloads, and consumes both source sequences in publication and reduction
order. The existing state-only live-region reducer updates the region;
the application notification alone owns speech, urgency, history and
user rules. No global text cache or time-based deduplication is introduced.
Both input orders, repeated independent equal-text chess notifications,
mismatched causal identities, region state update and muted rules have
portable regression coverage. The proof producer must already have both
reports; asynchronous cross-provider pairing and adapter-native
attestation remain open. Legacy notification echo heuristics are not
changed; reader-console native provenance is not yet qualified.

Validation: 91 targeted runtime tests pass, zero failures, one ignored
existing soak; strict targeted Clippy, formatting, OpenSpec 29/29,
reconciliation and whitespace gates pass. Same pinned C0 extern artifacts
as previous checkpoints; core/corpus source unchanged. GitHub public
implementation branch published at previous checkpoint. CI run
47204750838 against 839c3c4c: format/reference, Windows workspace tests and
strict Clippy, Linux portable tests, Linux native workspace check and
RustSec passed as observed during this work. macOS portable running and
native workspace queued at last observation. OpenSpec run 47204757082
passed. These runs are not evidence for this later commit; dispatch
fresh CI on the new head. The shared CI Mac workspace check is not the
separate macOS native pilot qualification or a physical acceptance test.
No native hook, speech-owner files or other agent worktree modified.
No acceptance checkbox closed.

## Fourth checkpoint — capture and intent generation fences

Parent 6fb2585d544ef0058463d751b29287bd713b484e. An observation or command
prepared before a foreground A→B→A transition must not acquire the new
generation merely because its old structural identity still matches.
LiveEnvelope::new now requires the original capture_generation as its
first argument; send_live compares this generation with independently
published authority before source-order consumption or queue reservation.
Owner-attested paired reports must carry the same original generation.
NativeBroker::submit now requires expected_generation as its first
argument, bound to the original user intent or command snapshot.
Both changes are intentionally confined to the not-yet-migrated C1 typed
interfaces; no legacy producer call shape or C0 core type changed.

Migration for native owners and command agent:
1. Obtain a current LiveLease before native acquisition/intent preparation.
2. Preserve lease.generation through the capture or command lifetime.
3. Construct LiveEnvelope::new(lease.generation, metadata, event), or
   broker.submit(lease.generation, meta, operation).
4. Never refresh a delayed result's ticket at submission. Re-resolve and
   perform a new independent acquisition for a genuinely new request.
5. Continue to validate scope, source sequence, revision, sensitivity,
   permission and native owner affinity. A ticket alone is not authority.

Portable regression fixtures explicitly return to the same structural
foreground identity after a different provider, reject an old capture and
an old intent, and accept fresh work. Targeted pinned-rustc tests: 93 pass,
0 fail, 1 ignored existing soak. Strict targeted Clippy, formatting,
OpenSpec 29/29, reconciliation and diff checks pass.

GitHub CI for previous checkpoint 6fb2585d (run 47206402226):
macOS portable, Linux portable, Linux native check, format/reference and
RustSec passed; Windows full workspace and macOS native check running at
the observation before this commit. OpenSpec run 47206408281 passed.
Earlier 839c3c4c run 47204750838 passed all completed verification jobs
except macOS native check, which was cancelled (not a compilation result).
Dispatch fresh CI for this exact head. These are shared workspace gates;
the separate macOS native pilot and physical test are not qualified by
this result. No acceptance checkbox closed.

## Fifth checkpoint — query completion, owner retirement, console provenance

Parent 63dcee2fcd8482697f073256026d126207a8b2ee. Query facts and
their structural terminal record are now committed under one lifecycle
read fence and the bounded request ledger lock. Payload measurement occurs
before this fence; no native call occurs under it. Stale, cancelled or
overdue work cannot publish successful facts. An independently observed
changed post-state which cannot be reconciled with the still-current
generation faults the reader instead of preserving stale authority. A
result remains scoped to its original generation; this logical commit
does not guarantee later native effects or final speech dispatch.

Destroying a native owner retires its provider incarnation immediately,
before waiting for the ledger. Other explicitly resolved healthy
foreground providers keep their original lease deadline. The last
provider's loss faults/disarms; retirement contention also faults
conservatively. A retired owner cannot re-register or republish the
same provider incarnation. No automatic worker respawn.

NativeOwner::suppress_reader_console_echo is an opt-in, content-free
provenance interface. The native owner must independently establish
that the observed output consists entirely of reader-owned diagnostic
feedback, before acquiring its text. Text equality, application title
and temporal proximity are not proof. The interface validates the
original capture ticket, scope, sensitivity, registered source and
sequence, consumes that observation sequence, and increments a
saturating structural counter. It allocates no queued payload. Mixed
or uncertain output is not eligible. Independent application console
observations still follow the normal event path. Native adapters must
supply the actual provenance; no automatic native detection is claimed.

Validation on aiserver: 96 targeted runtime tests pass, zero failures,
one existing ignored soak. The new regression fixtures verify immediate
provider retirement with a surviving lease, no successful query result
when independent post-state differs, and content-free echo suppression
with independent application console delivery. Strict targeted Clippy,
format, whitespace, OpenSpec 29/29 and reconciliation pass. Same pinned
C0 extern artifacts; no core, native adapter or other agent files changed.

Previous checkpoint 63dcee2f: GitHub OpenSpec run 47209943539 passed;
CI 47209938001 passed Linux portable/native workspace, RustSec and
format/reference; Windows and macOS native checks running, macOS
portable queued at observation. Full CI for 6fb2585d (47206402226)
completed successfully across Windows, macOS and Linux (optional
30-minute soak skipped). Dispatch new CI for this exact checkpoint.
Native adapter migration, cross-provider asynchronous causal
correlation and final output fencing remain separate integration and
qualification obligations. No acceptance checkbox closed.

## Sixth checkpoint — explicit independent-source correlation

Parent ba8433e8506e13f8a69c8c9bf731600dfa133a46. Trusted foreground
group resolver can now call EventSink::pair_confirmed_foreground_reports
with the original generation and two independently obtained reports of
one positively established transition, including reports from separate
providers and clocks. Each must be in the current explicitly resolved
foreground group, with independently valid provider, source, object,
revision, scope and ordinary sensitivity. Local causal IDs are not
compared across independent sources. The resolver must establish the
actual shared transition; neither group membership, equal text, numeric
object identifiers nor clock coincidence suffices. Both original
envelopes are returned if proof construction is ineligible. Content
comparison happens outside the lifecycle lock; admission validates
the tickets again.

The paired notification owns presentation/rules while the region retains
its state-only update. Both registered sources retain their own
high-water marks. Independent source publication guards are nonblocking;
both sequence watermarks are preflighted before either is consumed.
A partially superseded already-constructed critical bundle faults
explicitly rather than silently discarding the remaining fresh report.
A wholly stale capture is rejected. Ingress still uses one charged slot
for the two reports and validates both metadata anchors at dequeue.
The cross-provider regression covers both report orders, unrelated
clocks and causal IDs, independent equal text, duplicate-sequence
preflight, stale foreground generation, partial supersession and
release of retained ingress bytes.

This is the bounded positive paired-report path, not an autonomous
asynchronous join index. The adapter/coordinator must possess both
reports and independently prove equivalence before submission; no
speculative waiting, inferred identity, or retrospective cancellation
of already-spoken output is added. Native capture/proof acquisition,
arbitrary focus/selection/alert triple correlation, background urgency
policy and physical acceptance still require integration. No changes to
other agents' files or acceptance checkboxes.

Portable targeted tests: 97 passed, 0 failed, 1 existing ignored soak.
Strict targeted Clippy, formatting, whitespace, OpenSpec 29/29 and
reconciliation passed. All required GitHub CI gates passed for
63dcee2f (47209938001) and ba8433e8 (47211307375), including both macOS
jobs, Windows workspace/clippy, Linux portable/native and RustSec;
OpenSpec runs 47209943539 and 47211313951 passed. These are previous
checkpoint results. Dispatch fresh full CI for this commit with the
existing opt-in 30-minute synthetic ingress soak enabled on Ubuntu.
The soak is a controlled synthetic test, not native or physical
qualification.

## Final acceptance review

See final-acceptance-review.md for the lifecycle race and recovery audit,
deterministic real-engine barriers, pair watermark preflight and
negative regressions, scoped independent presentation, local validation,
CI evidence ledger, D0 integration/rollback and readiness conditions.
Dedicated frozen interface reference with concrete Rust examples:
docs/allaloud/architecture/w1-command-runtime-handoff.md.
No acceptance checkboxes closed; corrected SHA GitHub verification and
native physical qualification remain explicit gates.

### Final automated qualification completed

Production SHA ac28210b147f4567906691b49921ba8010dccf70:
GitHub CI 47219580284 succeeded in all eight jobs, including the
30-minute corrected soak (84,333 rounds; 1,349,328 essential focus
events ordered; 18,890,592 mouse delivered; 8,095,968 deliberately
shed; queue max 242/256; charge peak 542,710 bytes and zero after each
drain; peak command RSS 52,584 KiB; no faults or failures).
OpenSpec 47219584793 succeeded. Full replay baseline checks passed on
Windows, macOS and Linux without changing reference files. Exact
evidence, limitations and D0 recommendation in final-acceptance-review.md.
C1 is ready for shared integration; native physical acceptance is
not claimed. Documentation-only follow-up; no source changes.
