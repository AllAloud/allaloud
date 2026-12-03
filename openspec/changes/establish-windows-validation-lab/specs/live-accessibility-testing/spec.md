## ADDED Requirements

### Requirement: Independent native validation stages
Live Windows validation SHALL use same-commit verified native artifacts and report each navigation, speech and shutdown outcome independently, preserving diagnostics for failures.

#### Scenario: Native or synthetic acceptance
- **WHEN** a fixture fails to become visible or an announcement times out
- **THEN** the failing scenario is identified, logs retained, and independent shutdown acceptance still runs.

### Requirement: Independent scenario acceptance and capability reporting
The laboratory SHALL use native hosted x64 and ARM64 execution and explicitly identify passed, failed, not-reached, not-tested and genuinely blocked capabilities. A failure in one suite SHALL NOT suppress independent suites or reader shutdown. Required assertions SHALL NOT be weakened or replaced by replay.

#### Scenario: A synthetic application is inaccessible
- **WHEN** native input changes a fixture's independently observed focus or value but the expected speech does not arrive
- **THEN** the functional assertion fails and both independent fixture events and reader diagnostics are retained.

#### Scenario: Runner audio hardware is absent
- **WHEN** the OS audio probe establishes that no default render endpoint exists
- **THEN** endpoint timing is explicitly blocked, while SAPI file synthesis remains a required independent check.

### Requirement: Source-bound artifact reuse and portable package validation
Native executable artifacts SHALL retain compiled commit, validation commit, build-input fingerprint, toolchain, machine and hashes. Harness-only changes MAY reuse binaries only if the native inputs and build environment match; downstream stages SHALL verify hashes, architecture and the current validation commit. Portable archives SHALL verify actual start and emergency stop in ordinary, spaced and supported UNC paths.

#### Scenario: A native source input changes
- **WHEN** the native build fingerprint changes
- **THEN** previously cached executable outputs SHALL NOT be reused.

#### Scenario: A cached binary is modified
- **WHEN** its SHA256 differs from the build manifest
- **THEN** validation fails before executing the binary.

### Requirement: Performance measurement separation
The laboratory SHALL distinguish input delivery, independent fixture focus callbacks, reader speech-log publication, runtime event stages, synthesizer output and physical audio. It SHALL report counts and p50/p95/p99 where meaningful and retain missing or invalid timing samples as such. Rapid navigation SHALL distinguish delivered fixture events from coalesced speech.

#### Scenario: A performance workload fails midway
- **WHEN** an assertion fails before all intended transitions are executed
- **THEN** the report preserves attempted, passed, failed and not-reached denominators without presenting partial measurements as complete.

### Requirement: Hosted and authorized local boundaries
Automation SHALL use disposable GitHub-hosted Windows runners only. Desktop cleanup SHALL be narrowly scoped to known hosted-runner interference and SHALL NOT suppress ordinary product or fixture failures. Licensed applications and physical audio SHALL have a separate documented authorized local checklist. Synthetic Electron and Tauri fixtures SHALL be isolated from production dependencies and use locked dependencies and native architecture verification.

#### Scenario: A licensed application or physical audio is unavailable
- **WHEN** a hosted runner cannot provide the capability
- **THEN** the limitation and separate authorized local acceptance procedure are documented.

### Requirement: Exact native evidence and artifact lineage
The lab SHALL select exact run-attempt artifacts by ID and compiled SHA, verify native architecture and independently report failed, blocked, not reached and passed cases.

#### Scenario: Exact native evidence and artifact lineage fixture
- **WHEN** An ARM64 run attempt fails guarded key injection, the next attempt passes, and both attempts have same artifact names; a stock voice has callbacks but no audio endpoint.
- **THEN** Only selected attempt artifacts enter coverage, PE architecture and hashes verified; prior failure retained; endpoint unavailable is blocked acoustic evidence, never reported as audible pass.
