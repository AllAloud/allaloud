## 1. Investigation and implementation
- [x] 1.1 Define expected keyboard/ARIA behavior and fixture provenance
- [x] 1.2 Build fixture and assertions for board, notation, dialogs, settings and focus stability
- [ ] 1.3 Run native CI and separately document authorized BlindBase manual acceptance

## 2. Verification
- [ ] 2.1 Run strict OpenSpec validation, applicable Rust quality gates, parity and live tests; record exact results, blockers and manual signoff.
- [ ] 2.2 Update handoff and archive only when acceptance is met.

Automated synthetic fixture (`tests/fixtures/blindbase-chess.html`) and deterministic assertions (`crates/okur-runtime/tests/native_qualification_lab.rs::lab_2_synthetic_blindbase_64_square_chessboard_notation_variations_and_dialog`) are verified on macOS Apple Silicon and Windows 11 ARM64; see [closed-beta acceptance ledger (2026-12-29)](../../../docs/allaloud/closed-beta-acceptance-ledger-20261229.md). Tasks 1.3–2.2 remain open pending owner-supervised live BlindBase desktop acceptance and independent sign-off.
