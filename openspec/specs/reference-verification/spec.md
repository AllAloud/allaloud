# reference-verification Specification

## Purpose
Describe a current, source- or CI-supported baseline invariant. This is not a platform completeness claim.

## Requirements

### Requirement: Immutable evidence baseline
Captured evidence and generated parity baseline SHALL be preserved and validated without hand-editing expectations.

#### Scenario: Baseline verification
- **WHEN** The parity test runs against the committed corpus
- **THEN** regression or stale baseline fails; report denominators and accepted divergences separately.
