## ADDED Requirements

### Requirement: Accessible settings and help
The reader SHALL provide keyboard-first settings, discoverable gestures, status and recovery guidance in available output modes.

#### Scenario: Observable accessible settings and help
- **WHEN** a user opens settings using only keyboard and selects an unavailable option
- **THEN** labels and consequences are accessible and failure does not leave the reader unusable.

### Requirement: Predictable profile transitions
The reader SHALL apply deterministic global/application profile precedence with versioned snapshots and safe fallback.

#### Scenario: Observable predictable profile transitions
- **WHEN** the user switches applications during queued output and changes voice preference
- **THEN** current context uses the intended profile, old callbacks cannot apply obsolete settings, and user can override or disable.

### Requirement: Recoverable configuration
The reader SHALL validate migration and preserve last usable configuration and accessible rollback without implicit permission or startup changes.

#### Scenario: Observable recoverable configuration
- **WHEN** a configuration file is invalid or an update fails halfway
- **THEN** the reader retains or recovers usable settings and exposes the failure without disabling existing reader or ordinary input.

### Requirement: Locale-independent commands and multilingual behavior
The reader SHALL separate semantic command IDs from translated labels, support explicit locale fallback and validate mixed-script segmentation and speech behavior.

#### Scenario: Observable locale-independent commands and multilingual behavior
- **WHEN** the UI language changes and user reads text mixing Hebrew, English and emoji
- **THEN** command intent is unchanged, available language information is honored, and unsupported language behavior is reported rather than fabricated.

### Requirement: Privacy-preserving support
The reader SHALL make diagnostic export explicit, reviewable and redacted, with no secret collection or automatic upload.

#### Scenario: Observable privacy-preserving support
- **WHEN** a user exports a report containing synthetic secret canaries
- **THEN** protected content is absent, sharing is user-authorized and ordinary reading remains offline.

### Requirement: Transactional accessible configuration
The reader SHALL retain previous valid settings on invalid import or interrupted save and expose a keyboard-accessible recovery route.

#### Scenario: Transactional accessible configuration fixture
- **WHEN** Import a profile with duplicate reserved emergency binding and invalid locale, interrupt a valid save, then restart and navigate settings with keyboard only.
- **THEN** Previous valid configuration remains usable, emergency gesture unchanged, error accessible, no partial settings or blocked input.
