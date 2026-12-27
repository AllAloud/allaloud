## ADDED Requirements

### Requirement: Qualified ordinary native workflow
The macOS closed beta SHALL require actual native evidence for the bounded ordinary desktop workflows on Apple Silicon macOS, with no forced incumbent-reader disable.

#### Scenario: Real ordinary application use
- **WHEN** a supervised tester performs the admitted macOS tasks for title/focus, text/caret, browser navigation, forms, file manager and settings
- **THEN** native reading and keyboard behavior are correct, useful and responsive; failures are reported and untested apps not claimed supported.

#### Scenario: Permission or runtime failure
- **WHEN** permission is denied or revoked, input protected, native provider disconnects, or a stop is required
- **THEN** protected content is not disclosed, ordinary input passes through, independent stop works, speech and native hook ownership retire, and the tester has a recoverable incumbent path.

### Requirement: Multilingual native speech and accessible settings
The macOS closed beta SHALL qualify ML-01..09 P0 English, Hebrew and Russian speech, offline operation and accessible settings.

#### Scenario: Mixed-language reading and persistence
- **WHEN** a tester reads the pairwise language switches including RTL/graphemes, changes voice or rate, interrupts speech, saves settings and restarts
- **THEN** actual selected native speech is correct or explicitly reports an unavailable capability, language and settings persist safely, interruption and recovery work, and private content remains local.

### Requirement: Native settings surface and isolated preview
The macOS UI SHALL present supported settings in native accessible controls through the shared typed dialog protocol and registry, without introducing a second production settings store. An explicit standalone preview SHALL neither start a reader nor access an existing settings profile or request permissions. Unsupported dialog surfaces SHALL be refused, not represented as functional.

#### Scenario: Native settings operation
- **WHEN** the tester opens Settings, changes a supported draft setting, uses Apply, Cancel, Done or Quit, or reopens the settings window
- **THEN** native controls expose their labels and values to assistive technology, draft changes are validated by the shared registry, Apply persists only to the authorized store, Cancel discards unapplied changes, and the preview can close independently of a reader.

#### Scenario: Fresh isolated preview
- **WHEN** the tester explicitly selects a preview profile destination
- **THEN** only a newly created private canonical directory is used; existing paths and symlinks are refused and the production profile remains untouched.

### Requirement: Truthful closed-beta acceptance
The candidate SHALL have exact native package, performance and independent review receipts before requesting owner authorization for restricted distribution.

#### Scenario: Candidate under review
- **WHEN** a candidate is presented for beta
- **THEN** recorded real app/native audio results, package integrity, recovery, dependency and comparable performance evidence distinguish passes from failures, mocks, skipped or unrun tests; no regression is silently waived and no release is published without separate owner approval.
