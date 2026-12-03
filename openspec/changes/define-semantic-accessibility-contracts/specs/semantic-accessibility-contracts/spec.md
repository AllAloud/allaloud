## ADDED Requirements

### Requirement: Scoped semantic object identity
The reader SHALL distinguish native provider identity, application/session lifetime and document-local buffer identity, and SHALL reject stale targets.

#### Scenario: Observable scoped semantic object identity
- **WHEN** a provider reuses an object identifier after an application or document changes
- **THEN** an earlier reference cannot navigate, activate or edit the new object.

### Requirement: Explicit semantic facts and provider capability
The reader SHALL represent unavailable, unsupported and known properties separately, including roles, states, relationships, geometry and available actions.

#### Scenario: Observable explicit semantic facts and provider capability
- **WHEN** a control lacks a selection property or provider becomes unavailable
- **THEN** the reader reports only supported facts, does not infer false or success, and offers a safe degraded path.

### Requirement: Native action result and consent
The reader SHALL bind actions to current target and native capability and verify observable effects; sensitive delegated side effects SHALL require explicit target/action/content-bound authorization.

#### Scenario: Observable native action result and consent
- **WHEN** an authorized target changes before an asynchronous action is dispatched
- **THEN** the stale action is rejected before dispatch and no unintended effect is reported or performed.

### Requirement: Provider-neutral contract
The reader SHALL support provider-specific adapters without requiring a platform to implement Windows-specific APIs.

#### Scenario: Observable provider-neutral contract
- **WHEN** AX, UIA/IA2 and AT-SPI fixtures expose different property sets
- **THEN** the same semantic contract represents supported facts and explicit gaps without fabricated equivalence.

### Requirement: Scoped query and action dispatch
The reader SHALL revalidate scope and capability immediately before native dispatch, expose cancellation-before-dispatch separately from unknown in-flight effect, and SHALL NOT automatically retry a non-idempotent action.

#### Scenario: Scoped query and action dispatch fixture
- **WHEN** Given fixture window A with target token 7 and a blocked action lane, submit Activate(A,7), switch to B which also has token 7, then release the lane.
- **THEN** No activation occurs in B or A, completion is Stale or CancelledBeforeDispatch; a separate fixture that blocks after native dispatch reports OutcomeUnknown if its deadline expires, never success for B, and no retry is made.

### Requirement: Bounded provider facts and partial results
The reader SHALL use explicit provider capability states, item/byte budgets and revision-scoped continuation tokens.

#### Scenario: Bounded provider facts and partial results fixture
- **WHEN** A synthetic provider exposes 10,001 children, a cycle, an unsupported selected property and a delayed page; request pages of at most 1,000 nodes, then retire the root.
- **THEN** Every response is bounded and marks partial where appropriate, the cycle terminates, unknown selection is not false, retired continuation fails Stale; the current root is unchanged.
