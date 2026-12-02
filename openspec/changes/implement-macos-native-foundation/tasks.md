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
