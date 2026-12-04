# W1-COMMAND routing preparation — production evidence

Status: **local verification passed; hosted extended qualification pending**.
This is a provisional evidence record, not a declaration of final production
qualification or permission to enable interception.

## Exact identity

- Reviewed foundation: 207f831588f2a0cc7900f6dc190cfc6b1ba6a16a.
  Accepted standard CI 47336055869, OpenSpec 47336060842.
- Production candidate: 58d00451fd2e9d594fec57cffd0686f322475d7e.
- Branch: openspec/implement-semantic-command-profiles.
- Evidence is maintained in a subsequent documentation-only commit.
- Native adapter and historical corpus files unchanged by this follow-up.

## Local exact-SHA evidence (aiserver, optimized Linux x64)

| Check | Result |
| --- | --- |
| Core unit tests | 787 pass, 0 fail, 3 ignored |
| Runtime unit tests | 167 pass, 0 fail, 2 ignored |
| Runtime doctest | 1 pass |
| Core/runtime strict Clippy; runtime all-targets/features after final repeat check | Pass |
| Format | Pass |
| Compile-checked adapter example | Pass |
| OpenSpec strict | 29/29 |
| Reconciliation validator | Pass |
| Windows laboratory Python assertions | 33/33 |
| First-party forbidden-call scan | 0 |
| Reference separation | 8 commits checked, pass |

Unit counts are from a repeat run with a clean exact production checkout.
Doctest, core Clippy and inventory generation passed before the final
repeat-only route-readiness recheck; runtime Clippy and adapter example
were rerun after that change. No historical fixture or acceptance baseline
was regenerated. Full hosted replay parity remains an exact-SHA CI gate.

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
from the exact production checkout. Two million offers in 6.03 s:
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

## Hosted exact-SHA verification

- [OpenSpec run 47345304875](https://github.com/AllAloud/allaloud/actions/runs/47345304875):
  completed successfully.
- [CI run 47345300159](https://github.com/AllAloud/allaloud/actions/runs/47345300159):
  workflow_dispatch with soak=true and command_soak=true. Both requested
  extended jobs present and running; standard matrix not yet complete.
  Actual results must be taken from this run at the exact production SHA,
  including the 30-minute C1 ingress soak and hosted command stress.
  Previous accepted CI cannot substitute for this run.

## D0 interface freeze and open dependencies

Use [the canonical runtime handoff](w1-command-runtime-handoff.md), not
historical summaries. Four dedicated native/W2 handoffs now refer to
the same command inventory, foreground-resync protocol and route gates.
The C0/C1 frozen signatures are retained, with additive dispatch progress,
resync and exact command-accounting surfaces. Keep one engine/reducer/
ledger. W2 final output and tagged callbacks, native owner/physical
qualification, W2-TEXT and W2-DOCUMENT scoped live routing remain
mandatory. Full interactive configuration/help, platform operations
and complete competitor profile parity remain deferred. No main merge,
native adapter work, mixed production mode, or release approval.

Chief acceptance and final exact-SHA hosted results remain required.
The broader OpenSpec acceptance tasks remain open; native tests are
not passed by synthetic evidence. Rollback is passive or separately
qualified previous configuration after independent removal/drain.
