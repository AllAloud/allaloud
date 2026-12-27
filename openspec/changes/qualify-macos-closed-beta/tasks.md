## 1. Admission
- [ ] 1.1 Confirm accepted converge-xa11y-upstream-foundation and Windows closed-beta review (shared blockers addressed first); record exact candidate and prior first-slice receipts, architecture and authorized tester/independent recovery plan.
- [ ] 1.2 Map existing and historical open requirements to this bounded scope, retain unresolved/deferred tasks and avoid duplicate test infrastructure.
## 2. Ordinary native workflows
- [ ] 2.1 Run exact native builds and existing CI/fixtures for Apple Silicon macOS; prove actual TextEdit, Finder, Safari/Chrome, native settings and authorized BlindBase tasks covering focus/title, text/caret, browser headings/links/forms, keyboard navigation and interruption.
- [ ] 2.2 Verify AX observer generation/recovery, CGEventTap keyboard pass-through, TCC accessibility/input permission grant and revoke, secure-input/IME handling, native local speech and actual VoiceOver coexistence/handover. Independent stop must release taps and speech even when provider hangs. No forced VoiceOver disable.
- [ ] 2.3 Verify event identity, bounded work, stale/uncertain actions, permission revoke/regrant, native crash/disconnect and independent stop with full keyboard/speech retirement; no forced incumbent disable.
## 3. Speech and accessible settings
- [ ] 3.1 Verify actual native English/Hebrew/Russian speech and all ML-01..09 P0 acceptance including pairwise switches, Unicode/RTL, offline privacy, bounded input, voice/rate persistence and actual blind listening; distinguish logical vs audible evidence.
- [ ] 3.2 Verify keyboard-accessible settings UI, high contrast/scaling, save/reopen/restart, selected voice and rate, isolated profile recovery after corrupted settings, permission denial or loss.
## 4. Packaging, review
- [ ] 4.1 Qualify native application package and accessible onboarding, documented signing status, checksums, safe rollback; no Apple Developer purchase or notarization assumption. No additional screen recording permission without explicit necessity and approval.
- [ ] 4.2 Record same-workload output parity, latency/tails, CPU/RSS, app and audio results, failures and actual hardware/OS/build. Fix regressions or obtain explicit owner disposition.
- [ ] 4.3 Run cargo fmt --all --check; cargo clippy --workspace --all-targets --all-features -- -D warnings -D clippy::indexing_slicing -D clippy::string_slice; cargo test --workspace; applicable existing native/parity/invariants gates; openspec validate --all --strict. Record blocked/unrun jobs explicitly.
- [ ] 4.4 Independent reviewer confirms exact candidate evidence; owner separately authorizes distribution. Update canonical handoff and map old tasks without false closure, archive only independently accepted change.
