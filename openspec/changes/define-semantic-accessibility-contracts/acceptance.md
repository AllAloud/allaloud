# Acceptance and implementation gate

Normative catalog: docs/allaloud/architecture/acceptance-catalog.csv and supplementary-acceptance.csv; source-crosswalk.csv retains source-specific native and shared obligations. All cases NOT RUN unless actual evidence is attached in implementation branch. Unsupported does not satisfy an advertised capability. Use qualification-protocol.md and contract-implementation.md.

## Dependencies and ownership

- W0-CONTRACT: C0; prerequisites W0-INTEGRATION; owner Shared interface owner; exclusive scope okur-core/{semantic_contract,event,aom,actions}.rs; okur-runtime/events.rs; portable contract fixtures; gate G0 types, compatibility and fake provider.

## Capability cases

### AC-AA-OBJ-01 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Button Save, mixed checkbox, disabled edit; provider lacks selected flag; reused native token.
- When: Read facts, retire process and resolve original token.
- Then: Correct role/name/state; unsupported selected != false; retired reference rejected, no action on replacement.

### AC-AA-OBJ-02 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Tree parent P, labeled child C, relation cycle P→C→P; virtual list only 10 of 100 loaded.
- When: Traverse relations and review children within budget.
- Then: Correct label/relationship, bounded traversal, loaded and total distinct, native focus unchanged.

### AC-AA-OBJ-03 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Native focus remains on first button; object review on second.
- When: Move object review twice, report focus, then explicitly focus review object.
- Then: Review independent, first button still native focus until explicit authorized focus, actual focus observed.

### AC-AA-OBJ-04 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Two controls A/B with same name, action lane barrier before and after dispatch.
- When: Activate A then switch before dispatch; repeat with native action already entered.
- Then: No pre-dispatch wrong target; late effect OutcomeUnknown, no auto retry or new-target success; geometry tied to scope.

### AC-AA-API-01 — P0
**Scope/evidence:** Windows x64 and ARM64; equivalent other OS paths separately qualified; Q1 portable + Q2 native.
- Given: Separate UIA-only, IA2-only, MSAA-only and Java/native legacy fixture runs on Windows x64 and ARM64.
- When: Read focus, state and activate supported control in each.
- Then: Each provider independently verified; no fallback masquerades as provider coverage; unsupported Java/legacy blocked for claim.

### AC-AA-API-02 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Two providers expose overlapping focus and distinct alerts with equal text.
- When: Deliver both orders, then disconnect preferred provider.
- Then: One report only for proven same transition; distinct alerts remain; fallback explicit and current.

### AC-AA-API-03 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 portable + Q2 native.
- Given: Provider disappears while paging and reconnects with reused token.
- When: Query, disconnect, resume, retry using new provider identity.
- Then: Old continuation rejected, health transition observed, bounded retry, no old object reused.


## Source obligations

The following source-specific distinctions must be addressed for their mapped cases, not silently dropped. A deferred native expansion is not promoted by passing its shared baseline case. For supplementary IDs run the explicit C-NV variant in supplementary-acceptance.csv.

- TO-SEC-04 → AC-AA-OBJ-04: Qualification required; Request action after target, content or permission changes: no side effect; require fresh consent
- TO-AX-01 → AC-AA-OBJ-01, AC-AA-OBJ-02: Qualification required; Fixture button, mixed checkbox, disabled edit: accurate semantics
- TO-AX-02 → AC-AA-API-03: Qualification required; Timeout and absent value differ from unchecked or empty
- TO-AX-03 → AC-AA-OBJ-01: Qualification required; Destroy/recreate element and reuse PID: old handle rejected
- TO-AX-04 → AC-AA-OBJ-02: Qualification required; Navigate cyclic/large tree without unbounded queries
- TO-AX-07 → AC-AA-API-02: Qualification required; Missing global focus: direct app focus; conflicting sources rejected
- TO-NAV-02 → AC-AA-OBJ-04: Qualification required; Activate synthetic button once; stale target rejected
- OBJ-01 → AC-AA-OBJ-01: Qualification required; Epoch-scoped provider identity; explicit absent versus unknown role/state/value. Synthetic provider identities, stale references and unsupported actions; verify native target.
- OBJ-02 → AC-AA-OBJ-02: Qualification required; Typed labels, descriptions, ownership, grouping and relationships. Synthetic provider identities, stale references and unsupported actions; verify native target.
- OBJ-03 → AC-AA-OBJ-03: Qualification required; Navigate native tree without moving application focus; separate review anchor. Synthetic provider identities, stale references and unsupported actions; verify native target.
- OBJ-04 → AC-AA-OBJ-04: Qualification required; Capability-checked action and geometry with stale-target rejection. Synthetic provider identities, stale references and unsupported actions; verify native target.
- API-01 → AC-AA-API-01: Qualification required; UIA/IA2/MSAA supported-provider matrix; no cross-platform emulation. Provider switch/disappearance and degraded mode without inventing properties.
- API-02 → AC-AA-API-02: Qualification required; Correlate provider observations of same target/action; avoid fixed precedence alone. Provider switch/disappearance and degraded mode without inventing properties.
- API-03 → AC-AA-API-03: Qualification required; Discovery, health, disconnect and explicit unsupported operations. Provider switch/disappearance and degraded mode without inventing properties.
- NV-RUN-06 → AC-AA-API-03: Qualification required; Application/session lifecycle; retire obsolete work.
- NV-AX-01 → AC-AA-OBJ-01, AC-AA-OBJ-02: Qualification required; Core control roles/states/relations.
- NV-AX-02 → AC-AA-API-03, AC-AA-OBJ-01: Qualification required; Unknown property distinct from false; provider health.
- NV-AX-03 → AC-AA-OBJ-01, AC-AA-API-03: Qualification required; Object generation and native lifetime.
- NV-AX-04 → AC-AA-OBJ-02, AC-AA-OBJ-03: Qualification required; Tree relationships and independent review.
- NV-AX-05 → AC-AA-API-02: Qualification required; Focus accuracy across providers.
- NV-AX-07 → AC-AA-API-03: Qualification required; Fallback and compatibility corrections scoped.
- NV-AX-21 → AC-AA-API-01: Qualification required; UIA explicit provider test.
- NV-AX-22 → AC-AA-API-01: Qualification required; MSAA and IA2 separately verified.
- NV-AX-23 → AC-AA-API-01: Qualification required; Java/native legacy coverage separate.
- NV-AX-24 → AC-AA-API-02: Qualification required; Multi-provider arbitration, no duplicate feedback.
- NV-AX-25 → AC-AA-API-03: Qualification required; Native handle and resource lifetime.
- NV-NAV-01 → AC-AA-OBJ-03: Qualification required; Review independent of native focus.
- NV-NAV-02 → AC-AA-OBJ-04: Qualification required; Verify actual target/outcome before reporting success.
- NV-NAV-03 → AC-AA-OBJ-02: Qualification required; Virtualized list/tree loaded versus total distinction.
- NV-NAV-04 → AC-AA-OBJ-02: Qualification required; Modal dialogs, sheets and prompts; focus restoration.
- NV-TXT-21 → AC-AA-API-01: Qualification required; Provider-specific ranges; no offset equivalence assumption.
- NV-SEC-04 → AC-AA-OBJ-04: Qualification required; Additional explicit target/action/content-bound consent for send/purchase/clipboard/remote; revoke on change.
- NV-VAL-21 → AC-AA-API-01: Qualification required; Windows native x64/ARM64 architecture matrix, installed/portable.

## Acceptance and rollback

Attach exact SHA, provider/OS/app and result schema, pass/fail/blocked/unsupported, positive and negative assertions, stage budgets and retained parity. Do not claim native or acoustic/tactile evidence from simulation. Revert or disable the changed adapter/profile and restore prior qualified artifact if access, privacy, output or regression gates fail. No task marked accepted in this architecture branch.
