## ADDED Requirements

### Requirement: Synthetic accessible chess integration
Public integration tests SHALL exercise a synthetic accessible chess application without exposing the private BlindBase repository or personal data.

#### Scenario: Native or synthetic acceptance
- **WHEN** a synthetic chessboard move, notation focus or dialog changes
- **THEN** expected semantic speech and focus order are recorded and checked with versioned fixtures.
