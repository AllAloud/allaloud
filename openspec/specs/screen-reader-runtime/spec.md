# screen-reader-runtime Specification

## Purpose
Describe a current, source- or CI-supported baseline invariant. This is not a platform completeness claim.

## Requirements

### Requirement: Shared host dispatch
The Windows and Linux reader entry points SHALL dispatch into the shared host, while unsupported systems SHALL report unsupported runtime rather than claim a running reader.

#### Scenario: Baseline verification
- **WHEN** A supported or unsupported platform starts AllAloud
- **THEN** platform dispatch follows crates/allaloud/src/main.rs and run.rs; verify native CLI and portable compile.
