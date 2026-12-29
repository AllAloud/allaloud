## 1. Investigation and implementation
- [ ] 1.1 Inventory names and storage/installer identity, plan migration or explicit fresh profile
- [ ] 1.2 Change user-facing names systematically while preserving licenses and parity normalization
- [ ] 1.3 Verify packages, coexistence, rollback, privacy documentation and manual accessible install

## 2. Verification
- [ ] 2.1 Run strict OpenSpec validation, applicable Rust quality gates, parity and live tests; record exact results, blockers and manual signoff.
- [ ] 2.2 Update handoff and archive only when acceptance is met.

Product-facing **AllAloud** branding (`AllAloud.app`, `AllAloud Control Center`, private-beta archives, CLI description, guided onboarding, and rollback/uninstall documentation; internal `okur-*` crates and `okur.exe`/`okur-ui.exe`/`okur-macos-ui` binaries documented without risky churn) is verified in [private-beta decision & P0 acceptance ledger (2026-12-29)](../../../docs/allaloud/closed-beta-acceptance-ledger-20261229.md). Checkboxes remain open pending manual accessible install walkthrough, signing/installer credential decisions, and independent acceptance.
