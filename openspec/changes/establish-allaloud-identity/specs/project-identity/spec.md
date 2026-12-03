## ADDED Requirements

### Requirement: Independent identity with safe distribution
AllAloud user-facing packages SHALL use a consistent independent name, preserve attribution and avoid unsafe collisions with existing Okur installs.

#### Scenario: Native or synthetic acceptance
- **WHEN** an experimental package is installed, started and removed alongside existing settings
- **THEN** identity, executable, manifest and user data paths are consistent and rollback/uninstall is safe.

### Requirement: Reversible package identity and attribution
Packages SHALL preserve distinct application identity, exact build/architecture metadata and license notices; existing settings and incumbent reader must remain recoverable.

#### Scenario: Reversible package identity and attribution fixture
- **WHEN** In isolated supported desktop install or run portable package beside existing reader, verify identity/manifest, then fail update verification and roll back.
- **THEN** Distinct data paths and executable identity, correct manifest/checksums, prior usable state and attribution preserved; no unrequested privilege changes.
