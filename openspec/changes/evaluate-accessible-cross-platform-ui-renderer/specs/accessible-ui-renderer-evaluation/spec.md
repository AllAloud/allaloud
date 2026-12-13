## ADDED Requirements

### Requirement: Renderer-independent accessible settings
The reader SHALL preserve authoritative shared settings behavior and independent recovery across rendering alternatives, and SHALL require comparative actual screen-reader and native keyboard evidence before adopting a replacement renderer.

#### Scenario: Candidate renderer comparison
- **WHEN** the same settings model is rendered through native controls and a cross-platform candidate
- **THEN** control semantics, focus, keyboard actions, settings application and rollback are verified independently, including native ARM64 support, low-vision behavior and mixed-direction labels, before production adoption.

#### Scenario: Renderer failure
- **WHEN** the optional renderer or graphics backend fails
- **THEN** independent stop and accessible native recovery remain available without dependence on the failed renderer or speech engine.

#### Scenario: Deferred migration
- **WHEN** initial Windows preview stabilization is ongoing
- **THEN** native controls remain in use and this evaluation introduces no competing runtime owner or new release dependency.
