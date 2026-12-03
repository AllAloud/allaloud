# Acceptance and implementation gate

Normative catalog: docs/allaloud/architecture/acceptance-catalog.csv and supplementary-acceptance.csv; source-crosswalk.csv retains source-specific native and shared obligations. All cases NOT RUN unless actual evidence is attached in implementation branch. Unsupported does not satisfy an advertised capability. Use qualification-protocol.md and contract-implementation.md.

## Dependencies and ownership

- W4-EXT-BASE: declarative pilot on first qualified target (initial Windows; switch target via coordinator); prerequisites W0-CONTRACT;W1-COMMAND;W3-APP-WIN; owner Extension profile owner; exclusive scope new declarative profiles/validation and adapter seam; existing apps retained; gate G2 core independent and scoped pilot.

## Capability cases

### AC-AA-EXT-01 — P2
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Declarative app A recipe with allowed action and forbidden capability.
- When: Validate, execute in A, attempt in B and offline.
- Then: Only granted scoped action, no network dependency, forbidden action rejected.

### AC-AA-EXT-03 — P2
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Two overlapping selectors and upstream app version change.
- When: Apply deterministic priority, disable rule, rerun task.
- Then: One intended adaptation, conflict visible, unmodified core available, no broad selector hijack.


## Source obligations

The following source-specific distinctions must be addressed for their mapped cases, not silently dropped. A deferred native expansion is not promoted by passing its shared baseline case. For supplementary IDs run the explicit C-NV variant in supplementary-acceptance.csv.

- TO-EXT-01 → AC-AA-EXT-03: Qualification required; Profile changes only intended synthetic app behavior
- TO-EXT-21 → AC-AA-EXT-03: Qualification required; Malformed rule rejected; default reader behavior intact
- EXT-01 → AC-AA-EXT-01: Qualification required; Versioned capabilities, scoped app/global commands, declarative first. Reject invalid/overprivileged profiles; revoke permissions and verify offline core unaffected.
- EXT-03 → AC-AA-EXT-03: Qualification required; App/version scope and regression maintenance, reusable recipes. Reject invalid/overprivileged profiles; revoke permissions and verify offline core unaffected.
- NV-OUT-06 → AC-AA-EXT-01: Qualification required; Authorized external speech/stop.
- NV-SEC-03 → AC-AA-EXT-01: Qualification required; Bounded provider/plugin failure and cancellation.
- NV-SEC-04 → AC-AA-EXT-01: Qualification required; Additional explicit target/action/content-bound consent for send/purchase/clipboard/remote; revoke on change.
- NV-EXT-01 → AC-AA-EXT-01, AC-AA-EXT-03: Qualification required; Scoped customization and conflict handling.
- NV-EXT-04 → AC-AA-EXT-01: Qualification required; Resource/privilege limits and fault containment.
- NV-EXT-21 → AC-AA-EXT-01: Qualification required; App-specific versus global commands/output observers; conflict policy.
- NV-VAL-22 → AC-AA-EXT-01: Qualification required; Stress repeated app/voice/device/extension cycles and sleep/wake.

## Acceptance and rollback

Attach exact SHA, provider/OS/app and result schema, pass/fail/blocked/unsupported, positive and negative assertions, stage budgets and retained parity. Do not claim native or acoustic/tactile evidence from simulation. Revert or disable the changed adapter/profile and restore prior qualified artifact if access, privacy, output or regression gates fail. No task marked accepted in this architecture branch.
