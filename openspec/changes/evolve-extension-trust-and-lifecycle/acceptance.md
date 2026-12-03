# Acceptance and implementation gate

Normative catalog: docs/allaloud/architecture/acceptance-catalog.csv and supplementary-acceptance.csv; source-crosswalk.csv retains source-specific native and shared obligations. All cases NOT RUN unless actual evidence is attached in implementation branch. Unsupported does not satisfy an advertised capability. Use qualification-protocol.md and contract-implementation.md.

## Dependencies and ownership

- W4-EXT-TRUST: trust/rollback + opt-in tools; prerequisites W4-EXT-BASE; owner Extension security/tooling owner; exclusive scope package validation, broker, local CLI/MCP fixture tooling; no script until separate approval; gate G3 scoped grants, safe extraction, revoke, rollback.

## Capability cases

### AC-AA-SPK-08 — P3
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 + Q2 + Q3 actual output or physical measurement where applicable.
- Given: Local authorized external speech client scoped to app A.
- When: Send short utterance, revoke, flood requests and issue user silence.
- Then: Revoked/flooded requests denied; user stop independent, no impersonation of emergency channel.

### AC-AA-EXT-02 — P2
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Known-good package v1, incompatible/corrupt v2, signed but ungranted package.
- When: Stage, validate, fail install, revoke, safe-mode rollback.
- Then: Atomic last-good state, signature not permission, no unsafe extraction or core outage.

### AC-AA-EXT-04 — P2
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Local developer fixture with app scope and time-limited authorization.
- When: Inspect structural facts, try wrong-app action, expire and revoke.
- Then: No protected data, denied wrong target, expired access rejected, ordinary reader works offline.

### AC-AA-EXT-TRUST — P2
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Signed package with invalid capability, malicious archive paths and expired signing trust.
- When: Validate staged package, revoke and rollback.
- Then: No file outside staging, ungranted permission denied, prior package retained.


## Deferred scope (not implementation tasks)

- AC-AA-EXT-SCRIPT: Future isolated script with infinite loop and forbidden filesystem/network access; Resource cap/kill verified, no access escape, core/emergency unaffected
- AC-AA-EXT-CONVERT: Future independently specified extension behavior and synthetic expected output; Behavior passes independently, no copied implementation or binary compatibility claim

## Source obligations

The following source-specific distinctions must be addressed for their mapped cases, not silently dropped. A deferred native expansion is not promoted by passing its shared baseline case. For supplementary IDs run the explicit C-NV variant in supplementary-acceptance.csv.

- TO-OUT-06 → AC-AA-SPK-08: Deferred source-specific expansion; Unauthorized process rejected; disconnect does not disrupt reader
- TO-OUT-22 → AC-AA-SPK-08: Deferred source-specific expansion; Opt-in synthetic game announcement cannot suppress core recovery
- TO-EXT-02 → AC-AA-EXT-02: Qualification required; Unsupported app version loads no unsafe adaptation
- TO-EXT-03 → AC-AA-EXT-TRUST, AC-AA-EXT-02: Deferred source-specific expansion; Tampered package rejected; core reader works
- TO-EXT-04 → AC-AA-EXT-02: Qualification required; Profile exceeds action scope: denied without blocking input
- TO-EXT-05 → AC-AA-EXT-04: Deferred source-specific expansion; Reviewed synthetic integration reproducible before distribution
- TO-AI-01 → AC-AA-EXT-04: Deferred source-specific expansion; Synthetic app inspection only within explicit scope
- TO-AI-02 → AC-AA-EXT-04: Deferred source-specific expansion; Revoke active trial; subsequent requests denied
- TO-AI-03 → AC-AA-EXT-04: Deferred source-specific expansion; Canary private text rejected from exported fixture
- SPK-08 → AC-AA-SPK-08: Qualification required; Optional scoped app requests, revocation and independent cancel. Measure audible onset and interruption separately from speech history, exercise voice/device changes and protected fields.
- EXT-02 → AC-AA-EXT-02: Qualification required; Trusted install/update/disable/revoke/uninstall and rollback. Reject invalid/overprivileged profiles; revoke permissions and verify offline core unaffected.
- EXT-04 → AC-AA-EXT-04: Qualification required; Local scoped inspection/replay; optional agents, no inference required. Reject invalid/overprivileged profiles; revoke permissions and verify offline core unaffected.
- NV-OUT-06 → AC-AA-SPK-08: Qualification required; Authorized external speech/stop.
- NV-OUT-23 → AC-AA-SPK-08: Qualification required; Diagnostic trace not physical output; external controller optional.
- NV-EXT-02 → AC-AA-EXT-02: Qualification required; Lifecycle, compatibility and rollback.
- NV-EXT-03 → AC-AA-EXT-02: Qualification required; Additional explicit package trust, safe extraction, revocation and provenance separate from behavioral trust.
- NV-EXT-05 → AC-AA-EXT-04: Qualification required; Independent contribution, compatibility metadata and review.
- NV-EXT-22 → AC-AA-EXT-02: Qualification required; Catalog optional, safe-mode restart without add-ons.
- NV-EXT-23 → AC-AA-EXT-04: Qualification required; Specialist workflows; no binary/add-on compatibility promise.

## Acceptance and rollback

Attach exact SHA, provider/OS/app and result schema, pass/fail/blocked/unsupported, positive and negative assertions, stage budgets and retained parity. Do not claim native or acoustic/tactile evidence from simulation. Revert or disable the changed adapter/profile and restore prior qualified artifact if access, privacy, output or regression gates fail. No task marked accepted in this architecture branch.
