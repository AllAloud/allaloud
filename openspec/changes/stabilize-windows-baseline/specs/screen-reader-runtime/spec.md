## ADDED Requirements

### Requirement: Recoverable runtime
The reader SHALL preserve keyboard access on driver failure and provide bounded recovery or an accessible stop, without silent loss of essential events.

#### Scenario: Native or synthetic acceptance
- **WHEN** the native driver or speech worker is deliberately interrupted in a synthetic test
- **THEN** keyboard input remains available, failure is observable and shutdown succeeds or the independent emergency path works.

### Requirement: Independent native bypass and bounded admission
The runtime SHALL use existing bounded ingress and supervision as the substrate, with typed admission, byte budgets, independent native bypass, and separate queued cancellation versus in-flight outcome.

#### Scenario: Independent native bypass and bounded admission fixture
- **WHEN** A native Windows x64 or ARM64 fixture blocks the provider and reducer, exhausts critical ingress and command capacity, and receives ordinary q while independent stop is invoked.
- **THEN** q reaches the target exactly once, stop remains independent, critical overflow is observable, no stale action is executed and the worker is quarantined; unsupported secure surfaces are not intercepted.

### Requirement: Unambiguous protected and offline operation
The runtime SHALL default to pass-through and refuse protected capture when native context is uncertain, retain local fallback and safe rollback.

#### Scenario: Unambiguous protected and offline operation fixture
- **WHEN** A synthetic protected edit receives PVT123 before delayed focus, permissions are revoked, and the selected optional voice is unavailable with network disconnected.
- **THEN** No secret enters history, speech, Braille or trace; normal keys pass, explicit local fallback or passive safe state, and no hidden network activity.
