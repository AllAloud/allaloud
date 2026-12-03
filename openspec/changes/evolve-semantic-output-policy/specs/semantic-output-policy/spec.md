## ADDED Requirements

### Requirement: Contextual semantic presentation
The reader SHALL render role, name, value, state and relevant context through user verbosity and locale policy without global text suppression.

#### Scenario: Observable contextual semantic presentation
- **WHEN** two distinct controls or deliberate repeat commands produce identical speech
- **THEN** each intentional interaction gets appropriate feedback without extraneous repeated context.

### Requirement: Interruptible scoped output
The reader SHALL cancel retired speech and reject stale callbacks while preserving independent urgent alert policy.

#### Scenario: Observable interruptible scoped output
- **WHEN** a rapid focus change interrupts queued read-all and an urgent notification arrives
- **THEN** obsolete speech does not resume and urgent feedback follows configured policy.

### Requirement: Native voice and playback recovery
The reader SHALL expose native voice/device health, provide supported offline fallback or an accessible failure, and distinguish callback timing from actual audible output.

#### Scenario: Observable native voice and playback recovery
- **WHEN** the selected synthesizer stalls or the audio device disconnects
- **THEN** the reader reports degraded state, preserves keyboard recovery and restores usable output or safe fallback without stale replay.

### Requirement: Protected output and diagnostics
The reader SHALL exclude protected values from every output/history and provide bounded opt-in diagnostics labelled by capture stage.

#### Scenario: Observable protected output and diagnostics
- **WHEN** a password field or reader diagnostic viewer is encountered
- **THEN** protected text is not retained or spoken, recursion is prevented, and history is not represented as heard audio.

### Requirement: Independent modalities
The reader SHALL preserve independently configurable speech, essential tactile presentation and optional sound/visual cues where supported.

#### Scenario: Observable independent modalities
- **WHEN** speech is muted while an attached tactile channel is enabled
- **THEN** essential semantics remain available through the supported channel without forcing speech.

### Requirement: Actual interruption and independent fallback
The reader SHALL separate submission, native callbacks and actual audible output, fence late marks, and preserve input recovery on output loss.

#### Scenario: Actual interruption and independent fallback fixture
- **WHEN** Start long synthetic utterance, trigger next focus, deliver late old mark, unplug or stall chosen voice route, then request fallback with network disconnected.
- **THEN** Old mark cannot move cursor, obsolete audio ceases within qualified acoustic budget, fallback is explicit and local if available, otherwise bypass if no healthy user-selected modality; no silent cloud activation.
