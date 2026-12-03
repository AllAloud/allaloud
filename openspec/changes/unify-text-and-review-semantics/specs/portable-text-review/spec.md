## ADDED Requirements

### Requirement: Revision-scoped text coordinates
The reader SHALL validate native offset conversions, grapheme boundaries and current revision, preserving selection direction and native layout where available.

#### Scenario: Observable revision-scoped text coordinates
- **WHEN** a document contains supplementary emoji, combining marks and Hebrew mixed with Latin and selection changes
- **THEN** the reader reports the intended text and selection, rejects invalid offsets, and does not edit a retired range.

### Requirement: Independent review and routing
The reader SHALL distinguish native focus, caret, object review, document review and continuous-reading position, and SHALL move native focus only on explicit validated routing.

#### Scenario: Observable independent review and routing
- **WHEN** the user reviews an object outside native focus then routes to a stale object
- **THEN** review leaves application focus unchanged and stale routing safely refuses.

### Requirement: Continuous reading progress
The reader SHALL scope progress markers, pause, resume and stop to a current reading session.

#### Scenario: Observable continuous reading progress
- **WHEN** a prior utterance callback arrives after focus switches and new read-all begins
- **THEN** the obsolete marker cannot advance or restart the new reading session.

### Requirement: Native editing and structural feedback
The reader SHALL report native text change, selection, formatting and annotations only as exposed, and preserve intentional editing and copying.

#### Scenario: Observable native editing and structural feedback
- **WHEN** a multi-tab editor changes tab during a delayed selection read
- **THEN** the old selection is not copied or edited and the active document identity is correctly conveyed.

### Requirement: Revision scoped Unicode boundaries
The reader SHALL preserve provider offset units and selection uncertainty, reject invalid or stale ranges, and implement shared grapheme navigation.

#### Scenario: Revision scoped Unicode boundaries fixture
- **WHEN** Given revision 1 text A😀é אב, native UTF-16 offsets 1 and 3 enclose emoji; request invalid offset 2, move by grapheme over é, then edit revision 2 and route revision 1.
- **THEN** Emoji maps to one scalar, offset 2 fails InvalidBoundary, combining sequence moves as one grapheme, RTL logical order and reported selection direction preserved, stale route rejected; protected sentinel absent from diagnostics.
