# speech-output Specification

## Purpose
Describe a current, source- or CI-supported baseline invariant. This is not a platform completeness claim.

## Requirements

### Requirement: Native Windows speech
The Windows experimental package SHALL expose native speech synthesis and the CI speech smoke SHALL execute independently of the live interaction result.

#### Scenario: Baseline verification
- **WHEN** A native Windows build runs speech-smoke.ps1
- **THEN** speech smoke succeeds on the tested x64 or ARM64 host or reports failure.
