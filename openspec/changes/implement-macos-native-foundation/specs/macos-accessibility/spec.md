## ADDED Requirements

### Requirement: Native macOS vertical slice
The macOS reader SHALL announce focused names and roles, support a minimal keyboard navigation command set, and stop safely after explicit permission checks.

#### Scenario: Native or synthetic acceptance
- **WHEN** an authorized Apple Silicon user navigates a synthetic native application
- **THEN** focus is announced using native speech, approved commands work, unrelated keys pass through and shutdown removes hooks and observers.

### Requirement: Scoped text acquisition
The native adapter SHALL convert supported native text ranges to the shared engine's character offsets, bound requests and reject malformed, obsolete or unauthorized samples without collecting secure input.

#### Scenario: Scoped TextEdit pilot
- **WHEN** the user explicitly opts into a synthetic TextEdit or fixture session and moves the caret
- **THEN** the native adapter supplies a bounded text context to the shared engine and leaves native application navigation keys unchanged.

#### Scenario: Unsupported or stale sample
- **WHEN** the native provider returns an invalid UTF-16 range, changes focus during acquisition, or the target is not authorized
- **THEN** the sample is rejected and no text-specific command is consumed against the obsolete target.

### Requirement: Reproducible native validation
The laboratory SHALL distinguish deterministic replay, native API execution, permission blocks and actual audible/manual acceptance, and SHALL restrict exported live records to synthetic fixture metadata.

#### Scenario: Permission-blocked runner
- **WHEN** the native runner lacks permission to inspect the fixture
- **THEN** it records a blocked test rather than a successful accessibility result.

#### Scenario: Synthetic probe
- **WHEN** a user explicitly runs the probe against the native fixture process
- **THEN** it reports structural focus and caret events and AX snapshot timing without dumping arbitrary application contents.
