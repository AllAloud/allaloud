## 1. Investigation and implementation
- [ ] 1.1 Inventory app rules and define extension API boundary, permissions and conflict policy
- [ ] 1.2 Implement one isolated declarative pilot with replay tests and fail-open validation
- [ ] 1.3 Validate offline operation, malformed profiles and disabled extension; review security before expanding

## 2. Verification
- [ ] 2.1 Run strict OpenSpec validation, applicable Rust quality gates, parity and live tests; record exact results, blockers and manual signoff.
- [ ] 2.2 Update handoff and archive only when acceptance is met.

## Chief implementation and acceptance gate
- [ ] Confirm stage prerequisites and exclusive ownership in docs/allaloud/architecture/work-packages.csv.
- [ ] Implement only assigned scope using contract-implementation.md; preserve legacy adapters and corpus.
- [ ] Run every applicable concrete case and distinct source obligation in acceptance.md; record exact result per provider.
- [ ] Verify rollback, performance and privacy gates; no unsupported feature counts as pass.
