# native-ui Specification

## Purpose
Document the current source or tested platform boundary, not full production readiness.

## Requirements

### Requirement: Separate UI host
The reader SHALL use a separate helper UI process through the runtime's UiSpawner and ui-model message contract when the helper is available.

#### Scenario: Baseline behavior
- **WHEN** a supported platform starts the helper UI
- **THEN** ProcessUiHost uses the shared protocol and exposes a closer; native UI accessibility needs separate live qualification.
