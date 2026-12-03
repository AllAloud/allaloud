## ADDED Requirements

### Requirement: Extension scope and permission
The reader SHALL enforce declared app/provider/version and operation capabilities, with accessible user consent, revocation and independent emergency control.

#### Scenario: Observable extension scope and permission
- **WHEN** a profile or extension attempts an operation outside its declared scope or after revocation
- **THEN** the operation is denied and ordinary reader behavior and native keyboard access remain available.

### Requirement: Package trust and rollback
The reader SHALL validate package identity, integrity, compatibility and safe extraction independently from behavioral trust, and provide accessible disable, uninstall and rollback.

#### Scenario: Observable package trust and rollback
- **WHEN** an update is invalid, incompatible or partially fails
- **THEN** no files escape intended scope, no unapproved effects occur, and last usable extension/core remains available.

### Requirement: Conflict and fault containment
The reader SHALL resolve app-specific and global command conflicts predictably and contain slow/failing extension work independently of critical reader operations.

#### Scenario: Observable conflict and fault containment
- **WHEN** a global command conflicts with an app profile and its extension stalls
- **THEN** the conflict is accessible, the extension can be disabled, and critical reader input/output/recovery remains responsive.

### Requirement: Scoped integration development
The reader SHALL offer optional locally scoped redacted inspection and independent replay/test support for integrations without requiring AI or network service.

#### Scenario: Observable scoped integration development
- **WHEN** an authorized diagnostic session expires or requests protected content or a sensitive delegated action
- **THEN** protected content is withheld, revoked scope cannot act, and sensitive actions require exact target/action/content-bound consent.

### Requirement: Optional external output requests
If external speech or other assistive output requests are exposed, the reader SHALL require explicit permission, source scope, priority, cancellation and revocation.

#### Scenario: Observable optional external output requests
- **WHEN** an unauthorized app submits output or a permitted app request is revoked
- **THEN** unauthorized or retired output is not emitted and core reader interruption remains under user control.

### Requirement: Scoped local extension authorization
The reader SHALL reject wrong-app targets and over-budget or untrusted extensions without disabling core navigation or emergency recovery.

#### Scenario: Scoped local extension authorization fixture
- **WHEN** Install a synthetic declarative recipe allowed for app A; switch to B during action resolution, load malformed selector and exhaust extension budget; expire local agent authorization.
- **THEN** No action in B, malformed/over-budget profile disabled or rolled back, ordinary screen reading remains offline and functional; expired agent receives no screen data or action permission.
