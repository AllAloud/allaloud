<!-- Implementation branch records its own completed items. This architecture copy does not certify acceptance; see baseline.md and source-audit.md. -->
## 1. Investigation and implementation
- [ ] 1.1 Retrieve both existing diagnostics; establish focus/mode/foreground traces and fixture readiness
- [ ] 1.2 Split same-SHA native build artifacts and replay/live/speech/shutdown; make portable tests mandatory; review injection and layer gates
- [ ] 1.3 Run x64/ARM64 matrix; record pass/fail per scenario and rerun without rebuilding

## 2. Verification
- [ ] 2.1 Run strict OpenSpec validation, applicable Rust quality gates, parity and live tests; record exact results, blockers and manual signoff.
- [ ] 2.2 Update handoff and archive only when acceptance is met.


## 3. Expanded mission acceptance
- [ ] 3.1 Implement isolated native, browser, real OS application, profile, own-UI, notification, recovery, and synthetic framework scenarios with machine-readable status and shutdown.
- [ ] 3.2 Implement independent synthetic focus/value event journal, paced and storm workloads, large-document and debug-stage timing, and report unit tests.
- [ ] 3.3 Implement source-fingerprinted native binary reuse, preserved compiled SHA, portable ZIP checksums and package acceptance.
- [ ] 3.4 Add hosted-only runner diagnostics and scoped readiness remediation; document authorized local suite and audio/device boundaries.
- [ ] 3.5 Obtain actual x64/ARM64 execution evidence for all expanded mandatory suites; diagnose remaining product and runner failures.
- [ ] 3.6 Verify exact-cache reuse and native Electron/Tauri fixture builds on both architectures; document real compatibility limitations.
- [ ] 3.7 Coordinate the shared monotonic trace schema with runtime agent; qualify actual interruption/audio onset only where supported.
- [ ] 3.8 Finalize coverage matrix and manual signoff; archive only after required acceptance.

## Chief implementation and acceptance gate
- [ ] Confirm stage prerequisites and exclusive ownership in docs/allaloud/architecture/work-packages.csv.
- [ ] Implement only assigned scope using contract-implementation.md; preserve legacy adapters and corpus.
- [ ] Run every applicable concrete case and distinct source obligation in acceptance.md; record exact result per provider.
- [ ] Verify rollback, performance and privacy gates; no unsupported feature counts as pass.
