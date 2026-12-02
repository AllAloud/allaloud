# accessibility-model Specification

## Purpose
Describe a current, source- or CI-supported baseline invariant. This is not a platform completeness claim.

## Requirements

### Requirement: Shared web mapping
Windows and Linux recorded web accessibility data SHALL use the shared web model rather than require the other platform's live driver.

#### Scenario: Baseline verification
- **WHEN** The portable model tests compile and run
- **THEN** the shared model and corpus replay do not require a native Windows driver.
