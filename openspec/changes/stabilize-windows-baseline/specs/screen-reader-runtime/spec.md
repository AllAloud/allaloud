## ADDED Requirements

### Requirement: Recoverable runtime
The reader SHALL preserve keyboard access on driver failure and provide bounded recovery or an accessible stop, without silent loss of essential events.

#### Scenario: Native or synthetic acceptance
- **WHEN** the native driver or speech worker is deliberately interrupted in a synthetic test
- **THEN** keyboard input remains available, failure is observable and shutdown succeeds or the independent emergency path works.
