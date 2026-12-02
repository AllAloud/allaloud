# build-and-packaging Specification

## Purpose
Describe a current, source- or CI-supported baseline invariant. This is not a platform completeness claim.

## Requirements

### Requirement: Architecture-specific artifacts
The experimental Windows workflow SHALL verify native executable machine architecture before publishing portable test artifacts.

#### Scenario: Baseline verification
- **WHEN** A Windows x64 or ARM64 package is produced
- **THEN** tests/windows/package.ps1 verifies the expected machine or fails.
