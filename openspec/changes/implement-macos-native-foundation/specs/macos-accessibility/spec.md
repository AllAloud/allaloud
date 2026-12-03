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


### Requirement: Rust-first native runtime
The native macOS runtime SHALL be authored in Rust using public Apple C APIs
and feature-minimal objc2 bindings when appropriate, retaining xa11y as its AX
infrastructure and sharing the cross-platform engine. Small Objective-C
interop and exception-safety shims MAY remain when safer than direct bindings.

#### Scenario: New native capability
- **WHEN** a native macOS capability is implemented or migrated
- **THEN** the implementation evaluates direct Apple APIs and the relevant objc2 bindings first, documents native thread, ownership, exception and callback safety, and preserves existing native acceptance gates.

#### Scenario: Swift dependency proposed
- **WHEN** a contributor proposes a Swift source, bridge, package or runtime dependency
- **THEN** a specific technical limitation of Rust bindings, evidence of materially better reliability or maintainability, and founder approval are required before implementation.

#### Scenario: Permissive Vosh reuse
- **WHEN** an independently verified permissively licensed Vosh component is useful
- **THEN** its relevant behavior may be ported to Rust with exact source provenance, required notices, independently tested invariants and no Swift dependency merely for code reuse.

#### Scenario: Exception boundary
- **WHEN** an Apple API can throw Objective-C exceptions or supply malformed foreign objects
- **THEN** the adapter MUST contain failures at a safe native boundary rather than allowing an exception or panic to terminate the screen reader, and retain a small Objective-C shim where needed.

### Requirement: Native owner migration without parallel semantics
The Mac adapter SHALL preserve owner-confined AX/CF, native tap and speech session, use shared typed scopes and admission, and advertise only separately qualified provider capabilities.

#### Scenario: Native owner migration without parallel semantics fixture
- **WHEN** On ARM64 native AppKit and TextEdit, acquire focus and caret, deny AX permission, hold native provider, switch application, invoke stop, restore permission and explicitly rearm.
- **THEN** Stale query cannot affect new focus, ordinary keys pass during deny/fault, no implicit VoiceOver disable; supported text range and actual native action verified separately. Physical tap and audible results required before support claim.

### Requirement: Provider-specific range and output evidence
The native adapter SHALL distinguish AX parameterized ranges, small value fallback, unsupported attributes, native voice/device capability and actual output.

#### Scenario: Provider-specific range and output evidence fixture
- **WHEN** Use long mixed Unicode text with wrapped lines in TextEdit and Safari where supported; compare default and Rust pilot speech backends with identical local voice settings.
- **THEN** Correct supported units and invalid-range rejection; unsupported provider is not a text pass; compare actual audio and recovery before backend promotion.
