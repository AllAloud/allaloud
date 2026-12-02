# settings-and-configuration Specification

## Purpose
Document the current source or tested platform boundary, not full production readiness.

## Requirements

### Requirement: Isolated settings folder
The run command SHALL accept a separate settings folder for test runs and load settings through SettingsFolder rather than write to an unrelated user's profile.

#### Scenario: Baseline behavior
- **WHEN** a reader is started with --settings pointing to a synthetic test folder
- **THEN** the reader loads and saves its settings in that folder, as exercised by the live fixture and settings_file tests.
