## ADDED Requirements

### Requirement: Opt-in bounded multilingual speech planning

The runtime SHALL reuse one portable evidence-based language planner under the
existing speech owner, with bounded input and output backing, exact source
coordinates and explicit local voice availability. Off and protected or unknown
content SHALL NOT enter automatic multilingual planning.

#### Scenario: Qualified portable source handoff

- **WHEN** an admitted document contains mixed supported scripts and arrives in arbitrary bounded UTF-8 chunks
- **THEN** the portable plan reconstructs all source text without duplication or missing bytes, preserves registered source coordinates and admits only one charged child at a time

#### Scenario: Stale owner or incomplete speech

- **WHEN** target, document, output, source, profile or manager generation changes, or a native child fails to start or retire
- **THEN** the owner refuses new speech/progress and retains uncertain native backing until verified release or owned process termination

#### Scenario: Native automatic switching activation

- **WHEN** automatic multilingual switching is requested on a native platform
- **THEN** actual local provider token and rate readback, audible switching, protected-field isolation, interruption and retirement SHALL be qualified with the existing independent recovery path before activation
