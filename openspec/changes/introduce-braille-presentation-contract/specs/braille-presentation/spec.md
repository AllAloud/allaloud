## ADDED Requirements

### Requirement: Independent tactile presentation
The reader SHALL represent focus, review, caret, selection and essential messages as braille frames independent of speech, with supported language/translation settings.

#### Scenario: Observable independent tactile presentation
- **WHEN** speech is disabled and user switches review tether and pans
- **THEN** the tactile presentation follows chosen anchor and transient messages restore previous context.

### Requirement: Revision-safe cell routing
The reader SHALL map routable cells to original scoped source positions, including contracted text, and refuse ambiguous or stale routing.

#### Scenario: Observable revision-safe cell routing
- **WHEN** a contracted cell maps to a changed document or generated label
- **THEN** the reader does not activate or insert at a wrong source position.

### Requirement: Scoped braille input
The reader SHALL bind input chords and pending composition to current supported device and verified edit target.

#### Scenario: Observable scoped braille input
- **WHEN** the display disconnects or focus changes during pending contracted entry
- **THEN** pending composition is safely canceled or committed according to explicit policy and never enters the wrong field.

### Requirement: Device ownership and evidence
The reader SHALL expose supported per-device capabilities and release/recover native transport independently of core input and speech.

#### Scenario: Observable device ownership and evidence
- **WHEN** a supported display disconnects, reconnects or is handed to another reader
- **THEN** no stale frame or phantom key occurs, ownership is accurately reported and physical device results are distinguished from virtual viewer.

### Requirement: Translation and specialized features
The reader SHALL validate custom tables and separately qualify input/output tables, routing, status cells and optional tactile features; unsupported specialized hardware SHALL be explicit.

#### Scenario: Observable translation and specialized features
- **WHEN** an invalid table or unsupported device feature is selected
- **THEN** the reader refuses it accessibly and ordinary supported output remains usable.

### Requirement: Real transport and revision qualification
The reader SHALL gate supported device claims on actual hardware routing, input, disconnect and ownership evidence rather than virtual viewer.

#### Scenario: Real transport and revision qualification fixture
- **WHEN** On supported 20/40-cell hardware, disable speech, present contracted text, route an acknowledged current frame, change revision and repeat old frame routing, then disconnect while composing.
- **THEN** Current routing reaches correct source position; old frame rejected, composition cannot leak into next target, device ownership released and reconnect obtains new session, no phantom keys. Viewer-only result cannot satisfy hardware gate.

### Requirement: Bounded independent Braille delivery

The reader SHALL bound per-display delivery to one pending replacement and one in-flight frame, invalidate stale routing on generation changes, and distinguish transport completion, device acknowledgement and physical observation.

#### Scenario: Write completes without correlated acknowledgement
- **WHEN** a transport reports successful write but cannot establish current frame acknowledgement or routing-event correlation
- **THEN** the reader reports only transport completion, refuses routing, and does not claim tactile qualification.

#### Scenario: Pending frame supersession and late acknowledgement
- **WHEN** a newer frame replaces a pending frame while an older frame is in flight and an old acknowledgement arrives
- **THEN** pending work remains bounded, the stale acknowledgement cannot authorize routing, and speech and ordinary keyboard access remain independent.

### Requirement: Protected Braille lifecycle

The reader SHALL invalidate pending inappropriate frames and routing authority on protected or unknown lifecycle transitions and exclude protected content and derived content from translation buffers, diagnostics and exports.

#### Scenario: Protection changes while transport is stalled
- **WHEN** a protected or uncertain focus transition occurs during a stalled write and pending composition
- **THEN** the reader cancels pending composition, prevents stale routing, attempts safe blanking where possible and reports residual tactile exposure if physical clearing cannot be confirmed.

### Requirement: Translation provenance and coordinates

The reader SHALL validate versioned table resources and preserve explicit native text coordinates, grapheme boundaries and conservative translation-cell relations for routing.

#### Scenario: Multilingual or non-bijective translation
- **WHEN** translation contains a contraction, multi-cell expansion, mixed direction text, combining character or generated label
- **THEN** only a verified original source boundary in the current revision is routable; ambiguous or generated targets are rejected and table errors retain the last valid configuration.
