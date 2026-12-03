# Acceptance and implementation gate

Normative catalog: docs/allaloud/architecture/acceptance-catalog.csv and supplementary-acceptance.csv; source-crosswalk.csv retains source-specific native and shared obligations. All cases NOT RUN unless actual evidence is attached in implementation branch. Unsupported does not satisfy an advertised capability. Use qualification-protocol.md and contract-implementation.md.

## Dependencies and ownership

- W1-MAC: C3 native safety + vertical slice; prerequisites W1-COMMAND; owner Mac adapter owner; exclusive scope okur-macos, xa11y-macos, tests/macos native fixture; shared entry paths only coordinator; gate G1 native and physical permission/input/recovery; G2 minimal native speech.
- W0-MAC-PILOT: existing native pilot evidence, no port edits; prerequisites W0-INTEGRATION; owner Mac adapter owner; exclusive scope existing Mac branch owner: native fixture and physical evidence; no shared interfaces; gate G0 native smoke; physical evidence remains separate.

## Capability cases

### AC-AA-MAC-AX — P0
**Scope/evidence:** macOS Apple Silicon; Intel only if separately qualified; Q1 portable + Q2 native.
- Given: Native Mac AX fixture with focus, label, selection, missing attribute and restart.
- When: Acquire minimal facts, bound tree query, retire app incarnation.
- Then: Correct scoped AX facts; absent distinguished, no raw CF handle escape, no protected data, native fixture not physical takeover claim.

### AC-AA-MAC-OPT — P1
**Scope/evidence:** macOS Apple Silicon; Intel only if separately qualified; Q1 portable + Q2 native.
- Given: Mac app requiring supported explicit accessibility opt-in.
- When: Probe capability, user consents, deny/revoke and retry.
- Then: No hidden permission escalation; app scoped opt-in only, unsupported path explicit.

### AC-AA-MAC — P0
**Scope/evidence:** macOS Apple Silicon; Intel only if separately qualified; Q1 + Q2 + Q3 actual output or physical measurement where applicable.
- Given: Mac ARM64 physical machine, default and opt-in Rust speech, VoiceOver fallback.
- When: Verify permission, ordinary typing/pairing, speech interruption, sleep and independent stop.
- Then: Native effects and audible results recorded separately, no lost keys or implicit VoiceOver disable, fallback available.


## Source obligations

The following source-specific distinctions must be addressed for their mapped cases, not silently dropped. A deferred native expansion is not promoted by passing its shared baseline case. For supplementary IDs run the explicit C-NV variant in supplementary-acceptance.csv.

- TO-AX-21 → AC-AA-MAC-AX: Qualification required; Malformed CF value and provider disconnect do not crash
- TO-AX-23 → AC-AA-MAC-OPT: Qualification required; App with documented opt-in disabled: clear unavailable status; user enables it and fixture behavior is verified
- TO-TXT-21 → AC-AA-MAC-AX: Qualification required; Same edit task in four providers; unsupported explicitly recorded

## Acceptance and rollback

Attach exact SHA, provider/OS/app and result schema, pass/fail/blocked/unsupported, positive and negative assertions, stage budgets and retained parity. Do not claim native or acoustic/tactile evidence from simulation. Revert or disable the changed adapter/profile and restore prior qualified artifact if access, privacy, output or regression gates fail. No task marked accepted in this architecture branch.
