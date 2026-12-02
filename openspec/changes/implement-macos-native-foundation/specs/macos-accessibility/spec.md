## ADDED Requirements

### Requirement: Native macOS vertical slice
The macOS reader SHALL announce focused names and roles, support a minimal keyboard navigation command set, and stop safely after explicit permission checks.

#### Scenario: Native or synthetic acceptance
- **WHEN** an authorized Apple Silicon user navigates a synthetic native application
- **THEN** focus is announced using native speech, approved commands work, unrelated keys pass through and shutdown removes hooks and observers.
