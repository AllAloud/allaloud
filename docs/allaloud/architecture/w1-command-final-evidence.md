# W1-COMMAND routing preparation — production evidence

Status: **shared production candidate fully CI-qualified and ready for D0
handoff**. All nine hosted CI jobs and hosted OpenSpec passed at the exact
production SHA. This does not authorize physical native interception or
release; downstream qualification and chief acceptance remain required.

## Exact identity

- Reviewed foundation: 207f831588f2a0cc7900f6dc190cfc6b1ba6a16a.
  Accepted standard CI 47336055869, OpenSpec 47336060842.
- Superseded executable implementation: 58d00451fd2e9d594fec57cffd0686f322475d7e.
- Corrected production candidate: c0504c40a3f3b1edd154a76ad3b397748cc5335b.
  The only change to executable source/test trees since 58d00451 is the
  exact non-user-facing metadata literal allowlist (21 entries); runtime,
  core source and examples are byte-identical.
- Branch: openspec/implement-semantic-command-profiles.
- Evidence is maintained in a subsequent documentation-only commit.
- Native adapter and historical corpus files unchanged by this follow-up.

## Local evidence (aiserver, optimized Linux x64)

| Check | Result |
| --- | --- |
| Core unit tests | 787 pass, 0 fail, 3 ignored |
| Core localization integration tests | 7/7 on corrected SHA |
| Runtime unit tests | 167 pass, 0 fail, 2 ignored |
| Runtime doctest | 1 pass |
| Core/runtime strict Clippy; runtime all-targets/features after final repeat check | Pass |
| Format | Pass |
| Compile-checked adapter example | Pass |
| OpenSpec strict | 29/29 |
| Reconciliation validator | Pass |
| Windows laboratory Python assertions | 33/33 |
| First-party forbidden-call scan | 0 |
| Reference separation | Passed (initial 8-commit check; final range rechecked) |

Unit counts were repeated on both exact revisions. Full core/runtime
package tests (including localization integration and doctest) passed
on the corrected SHA.
Doctest, core Clippy and inventory generation passed before the final
repeat-only route-readiness recheck; runtime Clippy and adapter example
were rerun after that change. No historical fixture or acceptance baseline
was regenerated. Full hosted replay parity passed on Windows, Linux and macOS at the exact candidate SHA.

## Inventory and bindings

[Machine-readable inventory](command-migration-inventory.json): 185
families, 287 entries. Every enum family is audited by tests, including
finite parameter values and dynamic family representatives. The route
classification has 148 detached document, 3 detached mode, 4 detached
clock status, 1 gated scalar focus, 1 gated explicit activation, 1 local
bypass and 129 deferred entries. Existing engine detached execution was
compared with inherited execution; representative heading, link and main
region behavior checked independently. A boundary no-op does not qualify
a native capability. No live document, object/review traversal, full
focus report, native text editing, interactive help or speech-policy
operation is newly enabled. Dependencies are recorded per entry.

Logical binding resolution: inherited desktop 181 IDs, laptop 189 IDs;
NVDA-style desktop, NVDA-style laptop and Mac-native candidates each
68 IDs. This is a binding inventory, not actual NVDA/VoiceOver parity.
Physical modifier mapping, conflicts, system shortcuts, IME and layout
qualification remain platform responsibilities.

## Stress and recovery

[All 20 measured command rounds](evidence/w1-command/58d00451-local-command-soak.json)
from the exact 58d00451 checkout. Two million offers in 6.03 s:
1,660,000 committed; 340,000 passed; 1,660,000 unique terminals.
Peak 64 slots / 53,784 charged inline lane bytes (under 65,536).
No aggregate percentile inferred from round percentile ranges.

| Metric (per-round ranges, nanoseconds) | Minimum | Maximum |
| --- | ---: | ---: |
| p50 | 956 | 1519 |
| p95 | 1018 | 2033 |
| p99 | 1497 | 2888 |
| max | 15706 | 193902 |

Mixed 24,000 commands / 3,000 typed observations, acceptance to terminal
drain p50/p95/p99/max (ns): 48772/70932/96190/2997816; eight-command batch
14179/22484/31647/2930172. Exactly accounted, with reducer fairness.

Synthetic foreground resync: 1,000 transitions, 100 intentionally injected
active-reduction conflicts yielded Busy, 1,000 successful publications,
0 terminal retirements. This is a controlled workload, not a measured
real application-switching incidence rate. Mixed foreground/mode/profile
recovery (1,000 samples per stage; p50/p95/p99/max in ns):
- prepare 75/76/94/133
- publish 298/309/440/678
- disarm 34/36/39/70
- queued cancel 124/131/188/338
- terminal consume 361/371/509/733

Tests include a genuinely blocked existing-engine reducer past the host's
50 ms grace interval, independent emergency stop, unresolved inventory
and late unique terminal, native in-flight action/late outcome, cooperative
resync while actual reducer is blocked, old session/witness rejection,
sleep/resume and document/output revocation. See the
[atomicity audit](w1-command-atomicity-and-recovery.md) for the precise
commitment boundary and unavoidable process-termination limitation.
No total RSS or physical latency inference from charged lane bytes.

## Hosted verification and correction

Superseded implementation 58d00451:
- [OpenSpec 47345304875](https://github.com/AllAloud/allaloud/actions/runs/47345304875) passed.
- [CI 47345300159](https://github.com/AllAloud/allaloud/actions/runs/47345300159)
  dispatched both opt-in soaks. The hosted command stress job 145083299593
  passed in 3.92 s: 2,000,000 offers, 1,660,000 commitments and unique
  terminals, 340,000 passes, peak 64 slots / 53,784 bytes. All rounds:
  [hosted command evidence](evidence/w1-command/58d00451-hosted-command-soak.json).
- The two platform-neutral jobs failed solely at the localization catalog
  check because 21 internal migration dependency descriptions were not
  yet listed in the non-user-facing literal catalog. The correction uses
  the existing exact per-file allowlist mechanism, no wildcard, disabled
  test, modified speech text or changed reference fixture. The corrected
  local full core/runtime tests passed including 7/7 catalog assertions.
- The superseded failing run was canceled to release branch CI concurrency;
  its ingress soak did not complete. Its passing command stress remains
  valid evidence for that exact SHA only.

Corrected production candidate c0504c40:
- [OpenSpec 47346017603](https://github.com/AllAloud/allaloud/actions/runs/47346017603)
  passed.
- [CI 47346011021](https://github.com/AllAloud/allaloud/actions/runs/47346011021)
  dispatched with soak=true and command_soak=true. Final attempt 2
  concluded success, all nine jobs green at the exact candidate SHA.
- Hosted command stress job 145086237819 passed on the corrected exact
  SHA in 3.05 s; [all 20 measured rounds](evidence/w1-command/c0504c40-hosted-command-soak.json).
  2,000,000 offers; 1,660,000 commitments and exact terminal count;
  340,000 passes. Peak 64 slots / 53,784 charged bytes. Per-round
  p50 430–450 ns, p95 441–481 ns, p99 481–681 ns;
  largest observed offer duration 270,427 ns. No aggregate percentile,
  native effect, or acoustic timing inference.
- Windows job 145086237328 passed full workspace Clippy, source and
  structure gates and tests; 2,058 passed / 0 failed / 205 ignored across
  reported test summaries. Linux portable job 145086237931 passed:
  1,504 passed / 0 failed / 10 ignored. IA2 and AT-SPI replay both match
  their exact committed baselines (byte-for-byte rendered comparison):
  IA2 12,818/13,414, AT-SPI 12,549/13,414; 392 accepted divergences each,
  zero errors. [Parity evidence with baseline hashes](evidence/w1-command/c0504c40-hosted-parity.json).
  Linux native workspace, format/reference integrity and RustSec passed.
- Both macOS jobs (145086237826 and 145086237885) were canceled by
  GitHub runner allocation, with no steps started. GitHub's annotations
  identify hosted macOS ARM64 capacity constraints. These are not code
  failures and not passes. A job-only rerun was rejected while the parent
  workflow remained in progress.
- C1 ingress soak job 145086237844 passed on the corrected exact SHA,
  1800.009322258 s, 84,688 rounds, 1,355,008 critical events delivered in
  order, 18,970,112 mouse events delivered, 8,130,048 replaceable mouse
  events shed, 84,688 stale page updates discarded and 84,688 current
  page updates delivered. Zero faults. Peak queue depth 242/256;
  retained ingress peak 542,710/4,194,304 bytes; critical queue-wait
  histogram upper p50/p95/p99 127/127/127 us. GNU time reports peak
  RSS 52,792 KiB for the test command (not the complete native reader),
  exit status zero. [Structured ingress evidence](evidence/w1-command/c0504c40-hosted-ingress-soak.json).
- Attempt 1 concluded failure due solely to the two canceled macOS jobs.
  After both extended soaks completed, a failed-job retry was submitted
  on the same exact SHA. Both macOS jobs acquired runners and passed:
  native workspace job 145105217427, portable tests and IA2/AT-SPI replay
  job 145105218052. The final workflow concluded success (attempt 2);
  previously successful jobs were carried forward without re-execution.
  [Attempt 1](evidence/w1-command/c0504c40-hosted-attempt1.json) and
  [final attempt 2](evidence/w1-command/c0504c40-hosted-attempt2.json)
  preserve exact job status and identities. No code changes or new soak required.
  Results from 58d00451 are not substituted for corrected exact-SHA
  qualification even though executable code is unchanged.

## D0 interface freeze and open dependencies

Use [the canonical runtime handoff](w1-command-runtime-handoff.md), not
historical summaries. The [D0 checklist](w1-command-d0-checklist.md)
contains the dependency/rollback gates and [full profile coverage](evidence/w1-command/c0504c40-profile-coverage.json). Four dedicated native/W2 handoffs now refer to
the same command inventory, foreground-resync protocol and route gates.
The C0/C1 frozen signatures are retained, with additive dispatch progress,
resync and exact command-accounting surfaces. Keep one engine/reducer/
ledger. W2 final output and tagged callbacks, native owner/physical
qualification, W2-TEXT and W2-DOCUMENT scoped live routing remain
mandatory. Full interactive configuration/help, platform operations
and complete competitor profile parity remain deferred. No main merge,
native adapter work, mixed production mode, or release approval.

All required shared exact-SHA hosted verification is complete. Chief acceptance
and subsequent integration/native qualification remain required.
The broader OpenSpec acceptance tasks remain open; native tests are
not passed by synthetic evidence. Rollback is passive or separately
qualified previous configuration after independent removal/drain.
