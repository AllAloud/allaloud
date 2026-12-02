# windows-accessibility Specification

## Purpose
Document the current source or tested platform boundary, not full production readiness.

## Requirements

### Requirement: Native control announcements
The native Windows driver SHALL deliver OS accessibility focus and dialog events to the shared engine; the synthetic x64 live fixture SHALL verify window title, focused button, Tab, dialog and edit focus.

#### Scenario: Baseline behavior
- **WHEN** the x64 synthetic desktop fixture runs
- **THEN** each expected announcement is detected after its action, or the test fails.
