## ADDED Requirements

### Requirement: Independent identity with safe distribution
AllAloud user-facing packages SHALL use a consistent independent name, preserve attribution and avoid unsafe collisions with existing Okur installs.

#### Scenario: Native or synthetic acceptance
- **WHEN** an experimental package is installed, started and removed alongside existing settings
- **THEN** identity, executable, manifest and user data paths are consistent and rollback/uninstall is safe.
