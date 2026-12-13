## ADDED Requirements

### Requirement: Automatic language spans in ordinary reading
The reader SHALL identify and route supported Hebrew, English and Russian text spans including single foreign words with or without declared language metadata, retain original logical text and boundaries, and provide deterministic handling of uncertain or conflicting metadata and user overrides.

#### Scenario: Unmarked mixed-script sentence
- **WHEN** a user reads an unmarked Hebrew sentence containing English words and a Russian phrase
- **THEN** appropriate available voices pronounce each supported span in original logical order without language announcements by default or lost or repeated words.

#### Scenario: Explicit metadata and ambiguity
- **WHEN** declared language changes inside a paragraph or conflicts with script evidence or ambiguous punctuation and names
- **THEN** the documented confidence and override policy selects a bounded language route or explicit fallback without modifying the source text.

### Requirement: Continuous original speech ownership
The reader SHALL represent language switches as part of a single scoped logical presentation with immutable profile and source mapping, preserving output ownership, original mark identity, bounded resources and independent cancellation.

#### Scenario: Interruption during a language transition
- **WHEN** a user interrupts mixed-language read-all at a voice boundary and a late completion or mark arrives
- **THEN** obsolete speech stops within the approved acoustic budget, stale callbacks cannot resume it or move the cursor, and the next current utterance proceeds through the original owner.

#### Scenario: Native voice failure mid-sentence
- **WHEN** a selected local voice fails or becomes unavailable during a mixed-language utterance
- **THEN** the reader uses only a permitted healthy local fallback or reports a bounded accessible failure, never silently sends text to a remote service, and preserves independent input recovery.

### Requirement: Language-aware accessible configuration
The reader SHALL offer keyboard-accessible automatic switching, metadata-only and off modes, preferred language and per-language voice and rate preferences, independent of interface and keyboard input language, with transactional persistence and rollback.

#### Scenario: Persist and restart
- **WHEN** a user selects local voices and rates for Hebrew, English and Russian and restarts
- **THEN** the exact verified configuration is restored, native readback confirms effective routes, and unsupported or unavailable voices are indicated accessibly.

### Requirement: Logical text and protected content
The reader SHALL preserve grapheme and source offset correspondence across speech segmentation and bidirectional text, and exclude protected values from detection, rendering, retained history and diagnostics under the existing redaction contract.

#### Scenario: RTL editing and protected field
- **WHEN** a user navigates and edits mixed Hebrew, Latin and Cyrillic text containing combining marks and emoji and then enters a protected field
- **THEN** caret, selection and character/word reading remain tied to the original text and protected content is neither detected nor retained.

### Requirement: Offline native and user acceptance
The first Israeli closed alpha SHALL require independently verified native multilingual playback, usable keyboard workflows and safe recovery on each offered Windows architecture, with actual listening evidence from consenting multilingual blind users and separately documented comparison to the VoiceOver quality reference.

#### Scenario: Offline ordinary application tasks
- **WHEN** a user reads and edits mixed-language content in qualified browser, editor, email/document and app workflows with network disabled after legitimate local voice provisioning
- **THEN** automatic switching, continuity, understandable pronunciation and independent interruption/recovery satisfy approved evidence thresholds without network or subscription dependency.

#### Scenario: Release boundary
- **WHEN** only portable segmentation, native submission callbacks or hosted fixture results are available
- **THEN** they are recorded as partial evidence and do not qualify the Israeli closed alpha or any other untested platform.
