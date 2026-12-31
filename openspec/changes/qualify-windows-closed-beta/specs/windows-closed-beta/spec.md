## ADDED Requirements

### Requirement: Qualified ordinary native workflow
The Windows closed beta SHALL require actual native evidence for the bounded ordinary desktop workflows on Windows x64 and ARM64, with no forced incumbent-reader disable.

#### Scenario: Real ordinary application use
- **WHEN** a supervised tester performs the admitted Windows tasks for title/focus, text/caret, browser navigation, forms, file manager and settings
- **THEN** native reading and keyboard behavior are correct, useful and responsive; failures are reported and untested apps not claimed supported.

#### Scenario: Permission or runtime failure
- **WHEN** permission is denied or revoked, input protected, native provider disconnects, or a stop is required
- **THEN** protected content is not disclosed, ordinary input passes through, independent stop works, speech and native hook ownership retire, and the tester has a recoverable incumbent path.

### Requirement: Multilingual native speech and accessible settings
The Windows closed beta SHALL qualify ML-01..09 P0 English, Hebrew and Russian speech, offline operation and accessible settings.

#### Scenario: Mixed-language reading and persistence
- **WHEN** a tester reads the pairwise language switches including RTL/graphemes, changes voice or rate, interrupts speech, saves settings and restarts
- **THEN** actual selected native speech is correct or explicitly reports an unavailable capability, language and settings persist safely, interruption and recovery work, and private content remains local.

### Requirement: Truthful closed-beta acceptance
The candidate SHALL have exact native package, performance and independent review receipts before requesting owner authorization for restricted distribution.

#### Scenario: Candidate under review
- **WHEN** a candidate is presented for beta
- **THEN** recorded real app/native audio results, package integrity, recovery, dependency and comparable performance evidence distinguish passes from failures, mocks, skipped or unrun tests; no regression is silently waived and no release is published without separate owner approval.

### Requirement: Ordinary x64 per-user beta installation

The approved x64 beta installer SHALL provide an accessible native Setup, ordinary Start Menu launcher and per-user uninstall, without PowerShell, elevation, UIAccess, auto-start, legacy profile mutation, or automatic reader activation. The reader binaries SHALL match independently qualified portable input. Preserve explicit user choice and existing native emergency stop. No signing claim without actual signing and verification.

#### Scenario: First launch and guarded upgrade
- **WHEN** a user completes installation and opens AllAloud from Start
- **THEN** the process launches Off in its dedicated marked settings, without altering SPI, autostart or incumbent-reader settings. Setup and uninstall SHALL refuse while its launcher/reader session is running.

#### Scenario: Uninstall and recovery
- **WHEN** the user stops, closes and uninstalls AllAloud Private Beta
- **THEN** only owned application files, shortcuts and per-user registration are removed; the isolated profile remains until separately chosen for deletion and unrelated data is untouched.
