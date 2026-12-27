## ADDED Requirements

### Requirement: Official upstream dependency admission
The reader SHALL prefer direct in-process official registry xa11y packages at one coherent version, initially 0.17.1, with immutable provenance and preserved notices.

#### Scenario: Foundation dependency verification
- **WHEN** the workspace and native target dependency graph is qualified
- **THEN** all five xa11y crate identities and versions are verified and no mixed vendor/registry duplicate remains on the admitted runtime path.

#### Scenario: Essential upstream primitive absent
- **WHEN** a required generic primitive is shown missing by a native reproducer and a supported local adapter is inadequate
- **THEN** a minimal MIT patch proposal and retirement plan are recorded for explicit owner approval before a fork, and no automatic upstream merge or outreach occurs.

### Requirement: Native safety and capability admission
The runtime SHALL use bounded, typed native capabilities and maintain privacy, event ordering, independent recovery, and explicit failure/uncertainty semantics across platforms.

#### Scenario: Permission revoked or protected input present
- **WHEN** a native capability becomes denied, protected, disconnected or stale
- **THEN** access and speech of protected content cease, stale operations are rejected, ordinary keyboard routing is fail-open, and no additional permission is requested without demonstrated necessity and explicit approval where required.

#### Scenario: Event identity and uncertain actions
- **WHEN** equal-text distinct events, duplicated deliveries, generation changes or uncertain action results occur
- **THEN** causal identity and ordering remain distinguishable, stale effects are rejected, non-idempotent actions with uncertain outcome are not retried blindly, and queues remain bounded.

### Requirement: Real integrated vertical slices and comparative qualification
The change SHALL demonstrate native ordinary-reader vertical slices on Windows and Apple Silicon macOS with real speech and independent stop, and SHALL preserve correctness and measured performance unless an explicit owner disposition covers a regression.

#### Scenario: Native ordinary application session
- **WHEN** an authorized supervised session starts after containment and independent stop preflight
- **THEN** actual app focus/title and text/caret are read, selected native speech is audible, interruption works, and ordinary/emergency stop releases keyboard and speech ownership without forcing the incumbent reader to be disabled.

#### Scenario: Performance and upstream updates
- **WHEN** an admitted candidate or proposed upstream update is compared
- **THEN** comparable outputs and measured p50/p95/p99, CPU/RSS, failures, and actual speech versus logical output are recorded; regressions are fixed or explicitly decided by the owner, and no update is merged automatically.
