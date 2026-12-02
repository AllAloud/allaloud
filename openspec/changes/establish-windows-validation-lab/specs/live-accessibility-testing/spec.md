## ADDED Requirements

### Requirement: Independent native validation stages
Live Windows validation SHALL use same-commit verified native artifacts and report each navigation, speech and shutdown outcome independently, preserving diagnostics for failures.

#### Scenario: Native or synthetic acceptance
- **WHEN** a fixture fails to become visible or an announcement times out
- **THEN** the failing scenario is identified, logs retained, and independent shutdown acceptance still runs.
