# live-accessibility-testing Specification

## Purpose
Describe a current, source- or CI-supported baseline invariant. This is not a platform completeness claim.

## Requirements

### Requirement: Synthetic desktop smoke
Live Windows tests SHALL exercise a synthetic desktop fixture and record fresh speech results, failing when the expected announcement is absent.

#### Scenario: Baseline verification
- **WHEN** An expected announcement times out
- **THEN** the workflow reports failure and retains available diagnostics rather than treating replay as a pass.
