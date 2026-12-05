<!-- Checked historical W0 items below refer to the reviewed pilot, not W1 shared-runtime acceptance. -->
## 1. Native runtime and interaction
- [x] 1.1 Approve port boundary and permission/onboarding design; audit AX backend and licensing.
- [x] 1.2 Implement initial AX observer, keyboard, speech adapters and emergency exit; portable tests.
- [x] 1.3 Review pinned permissive Vosh candidate; record source provenance and retain Apache license.
- [ ] 1.4 Compile/test all native-only paths on Apple Silicon CI, package and physically verify TCC, speech, VoiceOver coexistence and shutdown.
- [ ] 1.5 Verify native modifier behavior, fail-open, secure input, application switching and ordinary Tab order; add safe native actions and object navigation.

## 2. Text pilot
- [x] 2.1 Implement bounded scoped AXTextArea value and range collection; convert UTF-16 to engine scalar offsets; regression tests.
- [x] 2.2 Wire text context and passive movement/deletion semantic events to shared engine; explicit reading commands, bounded coalescing and stale-epoch guard.
- [ ] 2.3 Native TextEdit and AppKit fixture validation: character, word, line, paragraph, selection, deletion, continuous reading and rapid interruption.
- [ ] 2.4 Verify grapheme behavior, selection direction, line wrapping and RTL; implement safe text insertion and typing echo; improve request/event races and native paragraph navigation.
- [ ] 2.5 Broaden controlled editable text coverage only after recovery and privacy validation.

## 3. Native lab and application acceptance
- [x] 3.1 Create independently authored AppKit and HTML fixtures, fixture-only structural AX/caret probe and snapshot latency summary.
- [ ] 3.2 Verify lab packaging and physical fixture results; implement bounded tree/event capture, scenario driver, synthetic-only input automation, speech/audible measurements and fault injection.
- [ ] 3.3 Record reproducible application tests for Finder, Terminal, TextEdit, Settings, BlindBase and VS Code; coordinate with Windows lab.
- [ ] 3.4 Create browser dependent change after native readiness; acquire Safari/Chromium document snapshots and integrate shared AOM/virtual cursor; test dynamic updates.
- [ ] 3.5 Compare same-hardware task and latency results against VoiceOver and TurnOver; no GPL source import.

## 4. Verification and decision
- [ ] 4.1 Run strict OpenSpec, applicable workspace quality gates, parity and native CI; record exact evidence and blockers.
- [ ] 4.2 Stable app bundle identity and accessible onboarding; verify permission revocation, provider failure, speech failure, sleep/wake and crash recovery.
- [ ] 4.3 Complete eight-capability Apache feasibility matrix with native evidence; founder decides any license transition.
- [ ] 4.4 Update handoff and archive only after acceptance.


## 5. Rust-first native migration (founder approved)
- [x] 5.1 Adopt Rust-first design; investigate objc2 AppKit, Foundation, CoreGraphics, AVFAudio, CoreAudio and existing xa11y; document licensing and migration criteria.
- [x] 5.2 Initial migration: direct objc2 CoreGraphics preflight and Rust main-run-loop ownership using CoreFoundation and objc2; portable tests.
- [x] 5.3 Validate 5.2 on native CI; preserve fully green AX, window and speech gates (47058117727).
- [x] 5.4a Port event-tap lifecycle to Rust with direct C/objc2 CGEvent and CF ownership, portable policy tests and native lab coverage.
- [x] 5.4b Verify native synthetic callback and listen-only lifecycle (47058117727).
- [ ] 5.4c Verify physical fail-open, secure input, pairing and teardown parity.
- [x] 5.5a Implement narrow Rust AppKit/Foundation identity adapter with explicit exception containment; remove duplicate wrappers.
- [ ] 5.5b Verify native AppKit identity and synthetic fixture gates; retain AX exception boundaries.
- [x] 5.6a Implement opt-in Rust AVSpeech delegate and main-thread dispatch using shared speech queue; add dual native speech smoke gates.
- [x] 5.6b Verify native pilot compile and ordered callbacks/interruption; add voice enumeration and pause/resume acceptance (native synthetic PASS, 47186205262; acoustics separate).
- [ ] 5.6c Promote Rust speech only after recovery and real audio acceptance.
- [ ] 5.7 Evaluate CoreAudio for output-device changes and measurement only when a concrete requirement warrants it; no unnecessary low-level TTS stack.
- [ ] 5.8 Evaluate verified BSD-2-Clause Vosh parameterized text acquisition and observer lifetime components for Rust ports; record exact provenance and notices for actual adaptations.
- [ ] 5.9 Review remaining native shims, deployment compatibility and dependency/exception safety; any Swift exception requires separate founder approval.

## W0 pilot evidence
- [ ] Review W0 native safety, voice catalog and Unicode fixture changes with D0; see docs/allaloud/macos-pilot-handoff.md. Native and physical acceptance remain separate.

- [x] W0 named voice selection, Unicode and scoped checkbox action qualification on Apple Silicon: run 47176779195 at 2458aad181696e5bbe623c883cf4b5651da0a591; actual diagnostic artifact inspected. This is a native synthetic gate only.
- [x] W0 follow-up native synthetic gate: parameterized text, AppKit wrapped-line oracle, oversized-document refusal and bounded fragment, stale focus lease rejection, native pause/resume, rapid cancellation and development bundle PASS at f451f592c433c978bd86662f39930ff32d560205 (run 47186205262; diagnostic artifact inspected). Observer retirement implementation is present; independent provider restart/removal failure injection remains NOT RUN. Physical acceptance remains open.


- [x] W0 follow-up: native diagnostic classifier and CLI/AX probe resource measurements PASS at 0cacd5273e039cf6b5d448d59828d405cbec1955 (run 47188618442; actual diagnostics inspected). Not full-reader CPU, acoustic or physical acceptance.
- [ ] W0 recovery: native distinct-PID fixture restart, old lease retirement and new acquisition in one owner session. CI qualification pending; real provider stalls, TCC revocation and physical recovery remain separate.
## Chief implementation and acceptance gate
- [ ] Confirm stage prerequisites and exclusive ownership in docs/allaloud/architecture/work-packages.csv.
- [ ] Implement only assigned scope using contract-implementation.md; preserve legacy adapters and corpus.
- [ ] Run every applicable concrete case and distinct source obligation in acceptance.md; record exact result per provider.
- [ ] Verify rollback, performance and privacy gates; no unsupported feature counts as pass.
