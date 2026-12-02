# keyboard-and-navigation Specification

## Purpose
Describe a current, source- or CI-supported baseline invariant. This is not a platform completeness claim.

## Requirements

### Requirement: Engine navigation replay
Recorded keyboard commands SHALL be evaluated against the engine and virtual cursor using the committed reference baseline.

#### Scenario: Baseline verification
- **WHEN** The recorded parity suite runs
- **THEN** regressions in previously matched steps fail the baseline check; live keyboard capture is separate.
