## ADDED Requirements

### Requirement: Task-level application compatibility
The reader SHALL maintain a versioned task compatibility matrix for shell/file dialogs, text editors, terminals, browser/webviews, document authoring, spreadsheets, presentations, accessible PDF, communication and legacy/native applications.

#### Scenario: Observable task-level application compatibility
- **WHEN** a synthetic or installed application task is exercised
- **THEN** the recorded result distinguishes exact app/provider/OS/architecture/locale, actual native effect and output, with explicit unsupported or untested features.

### Requirement: Scoped application adaptation
The reader SHALL restrict application-specific semantic corrections to verified app/provider/version scope and preserve unrelated navigation.

#### Scenario: Observable scoped application adaptation
- **WHEN** an application module is disabled or its supported version changes
- **THEN** baseline core behavior remains available and unsupported corrections do not leak to another app.

### Requirement: Safe application task outcomes
The reader SHALL distinguish review from activation and verify target and resulting native state for application-specific actions, preserving ordinary shortcuts.

#### Scenario: Observable safe application task outcomes
- **WHEN** a multi-tab editor, spreadsheet, mailbox or terminal changes target before a delegated operation completes
- **THEN** no wrong document, cell, recipient or command is modified/submitted; unsupported or unverified outcome is explicit.

### Requirement: Native and semantic coverage
The reader SHALL separately qualify available native providers, embedded web editors, virtualized collections, dialogs, structured documents and inaccessible content fallback.

#### Scenario: Observable native and semantic coverage
- **WHEN** a virtualized list, accessible PDF or legacy control exposes incomplete information
- **THEN** the reader reports available content and known limits without fabricating total count, reading order or action success.

### Requirement: Task level evidence and upstream correction
The reader SHALL record OS/app/provider/profile/version and actual task effects for each claimed workflow, separating blocked, failed, unsupported and passed outcomes.

#### Scenario: Task level evidence and upstream correction fixture
- **WHEN** On corrected BlindBase, test notation and explorer with isolated JAWS, NVDA and AllAloud sessions; navigate identical games using native keys, record structural events and actual move announcements.
- **THEN** Each claimed AllAloud task has correct move and no duplicate or lost key; unsupported provider or failed activation not counted as pass. Other-reader results are evidence, not a reason to add unconfirmed app-specific workaround.
