## 1. Investigation and implementation
- [ ] 1.1 Inventory names and storage/installer identity, plan migration or explicit fresh profile
- [ ] 1.2 Change user-facing names systematically while preserving licenses and parity normalization
- [ ] 1.3 Verify packages, coexistence, rollback, privacy documentation and manual accessible install

## 2. Verification
- [ ] 2.1 Run strict OpenSpec validation, applicable Rust quality gates, parity and live tests; record exact results, blockers and manual signoff.
- [ ] 2.2 Update handoff and archive only when acceptance is met.

## Chief implementation and acceptance gate
- [ ] Confirm stage prerequisites and exclusive ownership in docs/allaloud/architecture/work-packages.csv.
- [ ] Implement only assigned scope using contract-implementation.md; preserve legacy adapters and corpus.
- [ ] Run every applicable concrete case and distinct source obligation in acceptance.md; record exact result per provider.
- [ ] Verify rollback, performance and privacy gates; no unsupported feature counts as pass.
