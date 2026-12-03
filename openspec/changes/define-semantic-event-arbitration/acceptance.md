# Acceptance and implementation gate

Normative catalog: docs/allaloud/architecture/acceptance-catalog.csv and supplementary-acceptance.csv; source-crosswalk.csv retains source-specific native and shared obligations. All cases NOT RUN unless actual evidence is attached in implementation branch. Unsupported does not satisfy an advertised capability. Use qualification-protocol.md and contract-implementation.md.

## Dependencies and ownership

- W1-ARBITRATION: C1 envelope/reducer; prerequisites W0-CONTRACT; owner Shared runtime owner; exclusive scope okur-runtime/events.rs, host.rs, watchdog.rs; okur-core/engine/{focus,page}.rs; no native hooks; gate G0/G1 scoped events, typed admission, causal fixtures.

## Capability cases

### AC-AA-EVT-01 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Ingress cap eight, ordered focus A→B→C, mouse flood and late label.
- When: Pause reducer, flood, resume and repeat essential overflow.
- Then: Only replaceable observations shed/counted, focus final correct or explicit fault/resync, no silent critical loss.

### AC-AA-EVT-02 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Live polite and assertive regions, background progress, independent identical alerts.
- When: Emit in both orders during read-all with notifications enabled/disabled.
- Then: Configured priority respected, background doesn't steal focus, identical independent alerts survive.

### AC-AA-EVT-03 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Other hook consumes bracket key but fixture changes accessible selection; delayed old input event.
- When: Process observations without reader key ownership, switch active app.
- Then: Selection event independently eligible, background state not foreground, stale command rejected.

### AC-AA-EPOCH — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Hold A document and focus query, navigate B, release A and old action.
- When: Check before admission, before dispatch and on return.
- Then: No A foreground output or stale action in B, retired result counted.

### AC-AA-ECHO — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: One proven atomic live/alert pair; two equal-text distinct alerts; console echoes output.
- When: Deliver different order and delay, switch app, repeat deliberate read.
- Then: One report for proven pair, independent repeats retained, own console recursion excluded without global text suppression.


## Source obligations

The following source-specific distinctions must be addressed for their mapped cases, not silently dropped. A deferred native expansion is not promoted by passing its shared baseline case. For supplementary IDs run the explicit C-NV variant in supplementary-acceptance.csv.

- TO-AX-05 → AC-AA-EVT-01, AC-AA-EVT-03: Qualification required; Rapid focus and value changes: latest correct focus, no duplicate storm
- TO-AX-22 → AC-AA-EVT-01: Qualification required; Late label arrives after focus, announce once only if still focused
- TO-WEB-06 → AC-AA-EVT-02: Qualification required; Polite and assertive region updates; no duplicate flood
- EVT-01 → AC-AA-EVT-01: Qualification required; Causal envelope, bounded admission, critical lane, traceable overflow. Inject same action via multiple sources and distinct equal-text actions; no stale output, essential events protected.
- EVT-02 → AC-AA-EVT-02: Qualification required; Respect urgency/background policy, repeated independent alerts and progress. Inject same action via multiple sources and distinct equal-text actions; no stale output, essential events protected.
- EVT-03 → AC-AA-EVT-03: Qualification required; User interaction epoch and cancellation of superseded asynchronous work. Inject same action via multiple sources and distinct equal-text actions; no stale output, essential events protected.
- NV-AX-05 → AC-AA-EVT-01: Qualification required; Focus accuracy across providers.
- NV-AX-24 → AC-AA-EVT-01: Qualification required; Multi-provider arbitration, no duplicate feedback.
- NV-WEB-06 → AC-AA-EVT-02: Qualification required; Live regions/background messages.
- NV-VAL-02 → AC-AA-EVT-01: Qualification required; Scalability and storms with partial data.

## Acceptance and rollback

Attach exact SHA, provider/OS/app and result schema, pass/fail/blocked/unsupported, positive and negative assertions, stage budgets and retained parity. Do not claim native or acoustic/tactile evidence from simulation. Revert or disable the changed adapter/profile and restore prior qualified artifact if access, privacy, output or regression gates fail. No task marked accepted in this architecture branch.
