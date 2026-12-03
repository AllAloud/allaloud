## ADDED Requirements

### Requirement: Causal feedback correlation
The reader SHALL correlate evidence-backed observations of one transition and SHALL preserve legitimate repeated actions and independent notifications.

#### Scenario: Observable causal feedback correlation
- **WHEN** a move produces focus, background notation selection and live announcement for the same confirmed action, followed by a distinct move with equal text
- **THEN** the first action receives one appropriate move report and the distinct action is not suppressed.

### Requirement: Scoped asynchronous results
The reader SHALL invalidate stale observations and actions on session, application, document or interaction change.

#### Scenario: Observable scoped asynchronous results
- **WHEN** a delayed capture finishes after switching to another document
- **THEN** it does not mutate current cursor, perform an action or announce retired content.

### Requirement: Bounded event policy
The reader SHALL retain essential ordering and fault observably rather than silently lose essential events at capacity, with independent keyboard recovery.

#### Scenario: Observable bounded event policy
- **WHEN** a burst exceeds capacity while a provider stalls
- **THEN** replaceable events may be shed with counters; critical loss triggers fail-open fault handling and recovery remains available.

### Requirement: Notification and diagnostics separation
The reader SHALL distinguish focused context, background and urgent notification policies and exclude its own diagnostic feedback loops without suppressing independent application output.

#### Scenario: Observable notification and diagnostics separation
- **WHEN** a console viewer displays the reader's own diagnostic announcement while another app emits the same words
- **THEN** the reader does not recursively reannounce its own output and independent valid application content remains eligible.

### Requirement: Causal arbitration across independent sources
The reader SHALL preserve independent native accessibility observations irrespective of keyboard interception, correlate only proven causal equivalents, and record loss and resync explicitly.

#### Scenario: Causal arbitration across independent sources fixture
- **WHEN** Inject atomic live and alert events from object A with the same confirmed transition; then a new transition with identical text, and the same text from object B; switch to another document while a capture remains pending.
- **THEN** The first pair produces one appropriate report, both later distinct transitions remain eligible, and old capture cannot replace the active document; no global text suppression.

### Requirement: Explicit live admission and recovery
The reader SHALL expose typed admission outcomes, bounded live payloads and independent emergency recovery.

#### Scenario: Explicit live admission and recovery fixture
- **WHEN** With test capacity 8, pause consumer, fill with replaceable mouse observations and then essential focus events until critical capacity exhausts.
- **THEN** Shed counts increase only for replaceable observations; essential overflow faults, ordinary keyboard passes within emergency budget, no further accepted stale work, and fresh session resynchronizes.
