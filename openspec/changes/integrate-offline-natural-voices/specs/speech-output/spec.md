## ADDED Requirements

### Requirement: Optional installed offline natural voice
The reader SHALL permit explicitly selected, compatible installed natural speech voices through its existing speech provider interface without requiring network access or an external adapter for ordinary operation.

#### Scenario: Audition installed voice
- **WHEN** a user or lab selects an exact installed voice identity
- **THEN** the lab selects that voice or reports failure, and does not report a silent or unknown voice as a successful audible sample.

#### Scenario: Optional provider unavailable
- **WHEN** an optional voice is missing or cannot synthesize
- **THEN** ordinary supported speech and independent emergency shutdown remain available; no automatic network voice or proprietary model download is required.

#### Scenario: Offline acceptance
- **WHEN** a candidate is claimed to support offline speech
- **THEN** an isolated native test demonstrates attributable speech with network unavailable and records architecture, voice identity, latency and interruption evidence.
