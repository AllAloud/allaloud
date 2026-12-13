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

### Requirement: Consented portable beta natural voice provisioning
For a new portable settings profile, the portable alpha SHALL prefer a preflight-qualified installed local natural voice after desktop instance admission. It SHALL NOT initiate adapter registration or model acquisition on ordinary startup. A separate explicit setup command MAY initiate the approved pinned, integrity-verified setup, respecting installation and elevation consent, conventional fallback, and safe-start bypass. No proprietary models or unlicensed binaries SHALL be redistributed.

#### Scenario: Installed local voice already qualifies
- **WHEN** a compatible installed natural voice passes the local preflight
- **THEN** the launcher selects it without unnecessary acquisition.

#### Scenario: Setup is unavailable or declined
- **WHEN** setup fails, times out, or required consent is declined
- **THEN** conventional speech remains available and no cloud voice is silently selected.


#### Scenario: Existing saved portable profile
- **WHEN** the normal portable launcher starts with an existing settings directory
- **THEN** it restores saved voice, rate, volume and keyboard preferences without a new natural-voice discovery or provisioning attempt or session defaults masking edits.

#### Scenario: Explicit safe start
- **WHEN** the user selects the safe launcher
- **THEN** it skips discovery and provisioning and requests conventional full speech with temporary default-voice, nonzero volume and conventional rate/pitch overrides (including scoped voice contexts) that do not replace saved preferences, while preserving independent stop and existing provider failure handling.
