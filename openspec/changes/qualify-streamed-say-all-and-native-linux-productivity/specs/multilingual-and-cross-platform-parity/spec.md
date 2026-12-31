## ADDED Requirements

### Requirement: Complete incremental Say All delivery
The native runtime SHALL stream every admitted nonblank line without a whole-document duplicate allocation or silent line-count truncation, with bounded retained history and exact single-owner callbacks.

#### Scenario: Large source completion
- **WHEN** an ordinary virtual or native document contains more than 512 lines
- **THEN** each line is visited in order through the last line, using original source coordinates and a bounded replay window

#### Scenario: Source change and reading controls
- **WHEN** the admitted document revision, app, protection, speech owner or output epoch changes, or the user pauses or skips
- **THEN** stale callbacks cannot advance a changed document; pause retains the interrupted line, backward at the start is a no-op, and forward past the end stops audio

### Requirement: Real Linux productivity qualification
Linux X11 qualification SHALL verify actual GTK helper focus and controls, AT-SPI2 source and table metadata, exact search and element outcomes, and real SSIP notification progression under isolated Xvfb with no protected content reads or speech.

#### Scenario: Isolated owned application
- **WHEN** the native qualification executes on supported Linux x64 or ARM64 runners against owned fixtures
- **THEN** required native outcomes and privacy checks must pass; an executed browser probe that fails cannot be reported as success, and unavailable browser capability must be recorded explicitly
