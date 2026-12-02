## 1. Investigation and implementation
- [x] 1.1 Approve port boundary and permission/onboarding design; audit AX backend and licensing
- [ ] 1.2 Implement bounded AX observer, keyboard and native speech adapters with mock tests and emergency stop
- [ ] 1.3 Compile/test on Apple Silicon CI and manual real Mac TCC, speech, VoiceOver coexistence and shutdown

## 2. Verification
- [ ] 2.1 Run strict OpenSpec validation, applicable Rust quality gates, parity and live tests; record exact results, blockers and manual signoff.
- [ ] 2.2 Update handoff and archive only when acceptance is met.

## 3. Native pilot follow-up
- [ ] 3.1 Verify physical Finder/TextEdit focus, audio, TCC, keyboard and VoiceOver fallback using the pilot protocol.
- [ ] 3.2 Add safe native AX actions, bounded editable text/selection and navigation/echo.
- [ ] 3.3 Investigate Safari/Chromium AX and add synthetic virtual-document conversion fixtures.
- [ ] 3.4 Establish stable bundle identity and accessible native onboarding; collect real latency measurements.
