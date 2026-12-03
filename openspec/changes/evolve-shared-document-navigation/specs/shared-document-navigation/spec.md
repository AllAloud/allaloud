## ADDED Requirements

### Requirement: Shared virtual document contract
The reader SHALL reuse one shared semantic document representation for supported native accessibility providers, with explicit load, partial, failed and complete state.

#### Scenario: Observable shared virtual document contract
- **WHEN** a provider times out during document acquisition
- **THEN** the reader distinguishes failure or partial content from an empty complete document and does not expose stale navigation.

### Requirement: Stable semantic navigation
The reader SHALL provide eligible heading, link, landmark, list, form, frame and table navigation and element lists where exposed, preserving valid anchors on dynamic updates.

#### Scenario: Observable stable semantic navigation
- **WHEN** a document adds content before the current heading and deletes another item
- **THEN** the reading anchor remains on the intended heading or reports explicit loss, and activation uses the current target.

### Requirement: Native interaction modes
The reader SHALL distinguish document navigation from native browser controls and embedded interactive editors and grids.

#### Scenario: Observable native interaction modes
- **WHEN** the user tabs from a page into address bar or active text widget and back
- **THEN** quick-navigation is active only in valid document context and native typing and selection are preserved.

### Requirement: Table and selection semantics
The reader SHALL expose supported headers, spans, nested tables, coordinates, selection and copy without fabricating missing structure.

#### Scenario: Observable table and selection semantics
- **WHEN** a nested virtualized grid exposes only some rows and selection changes
- **THEN** loaded versus total rows and actual headers are conveyed, and no wrong cell is modified or copied.

### Requirement: Partial document and background isolation
The shared buffer SHALL distinguish usable partial documents and complete snapshots and accept deltas only for matching scope and base revision.

#### Scenario: Partial document and background isolation fixture
- **WHEN** Load fixture A with 10,000 nodes, headings, table and form; hold A delta, switch B, deliver A delta, then edit 100 B nodes while keeping anchor.
- **THEN** First usable partial B remains active, A emits no active summary or changes cursor, B delta updates only matching revision and anchor retained if present; missing continuation is not complete; measure first usable and incremental budgets.
