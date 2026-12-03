## ADDED Requirements

### Requirement: Offline capability-scoped profiles
The reader SHALL support a versioned declarative profile pilot with restricted capabilities and no required network or AI service.

#### Scenario: Native or synthetic acceptance
- **WHEN** a profile is invalid or disabled
- **THEN** the core reader remains functional offline and normal keyboard access is preserved.

### Requirement: Versioned local recipe and native action scope
The declarative pilot SHALL use scoped manifest, pure bounded selector rules, deterministic precedence and native brokered actions; SHALL NOT depend on cloud or execute arbitrary native code.

#### Scenario: Versioned local recipe and native action scope fixture
- **WHEN** Validate synthetic app A recipe, enable it, change foreground to B during action resolution, then supply malformed rule and disable profile.
- **THEN** Only granted action in A; B unaffected, invalid rule rejected, built-in reading and emergency remain available offline.
