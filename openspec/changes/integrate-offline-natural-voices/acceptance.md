# Acceptance and implementation gate

Normative catalog: docs/allaloud/architecture/acceptance-catalog.csv and supplementary-acceptance.csv; source-crosswalk.csv retains source-specific native and shared obligations. All cases NOT RUN unless actual evidence is attached in implementation branch. Unsupported does not satisfy an advertised capability. Use qualification-protocol.md and contract-implementation.md.

## Dependencies and ownership

- W2-VOICE: existing Windows provider extension and qualification; prerequisites W2-OUTPUT;W1-WINDOWS; owner Voice owner; exclusive scope okur-windows/tts; okur/src/windows_setup and voice UI paths after interface freeze; no duplicated host changes; gate G2 exact installed local voice, fallback, audio, no cloud.

## Capability cases

### AC-AA-VOICE — P1
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 + Q2 + Q3 actual output or physical measurement where applicable.
- Given: Exact installed local natural voice with offline network and stock fallback.
- When: Preflight synthetic PCM, select and restart, simulate provider failure.
- Then: Exact ID and actual audible output; fallback latched once, no cloud/download without consent; provenance recorded.


## Source obligations

The following source-specific distinctions must be addressed for their mapped cases, not silently dropped. A deferred native expansion is not promoted by passing its shared baseline case. For supplementary IDs run the explicit C-NV variant in supplementary-acceptance.csv.


## Acceptance and rollback

Attach exact SHA, provider/OS/app and result schema, pass/fail/blocked/unsupported, positive and negative assertions, stage budgets and retained parity. Do not claim native or acoustic/tactile evidence from simulation. Revert or disable the changed adapter/profile and restore prior qualified artifact if access, privacy, output or regression gates fail. No task marked accepted in this architecture branch.
