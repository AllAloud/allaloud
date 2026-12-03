## ADDED Requirements

### Requirement: Synthetic accessible chess integration
Public integration tests SHALL exercise a synthetic accessible chess application without exposing the private BlindBase repository or personal data.

#### Scenario: Native or synthetic acceptance
- **WHEN** a synthetic chessboard move, notation focus or dialog changes
- **THEN** expected semantic speech and focus order are recorded and checked with versioned fixtures.

### Requirement: Independent chess input and announcement causality
The integration suite SHALL use independent native key and board-state evidence, and correlate only confirmed same-action events without suppressing deliberate repeats.

#### Scenario: Independent chess input and announcement causality fixture
- **WHEN** Synthetic chess fixture emits focus, notation and live events for one move, repeats equal text in another move, switches panes, then corrected BlindBase is tested separately with each reader.
- **THEN** One appropriate report for confirmed move, independent repeat preserved, actual board and key delivery verified; no assumed app-specific cause or private data export.
