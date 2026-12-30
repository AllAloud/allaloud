# linux-accessibility Specification

## Purpose
Document the current source or tested platform boundary, not full production readiness.

## Requirements

### Requirement: AT-SPI driver boundary
The Linux reader SHALL construct its native platform via the Linux driver and AT-SPI event source, with its own platform model rather than Windows native APIs.

#### Scenario: Baseline behavior
- **WHEN** the Linux native workspace is checked
- **THEN** allaloud-linux and its dependencies compile without a Windows native runtime.
