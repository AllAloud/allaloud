## 1. Investigation and implementation
- [ ] 1.1 Audit hooks, FFI, event queues, app lifecycle, settings and secure fields with source references
- [ ] 1.2 Add failure injection, event soak, latency distribution, privacy/advisory checks; fix only demonstrated problems
- [ ] 1.3 Run native suites and obtain manual Office, Explorer, browser, coexistence and safe shutdown acceptance

## 2. Verification
- [ ] 2.1 Run strict OpenSpec validation, applicable Rust quality gates, parity and live tests; record exact results, blockers and manual signoff.
- [ ] 2.2 Update handoff and archive only when acceptance is met.

## Chief implementation and acceptance gate
- [ ] Confirm stage prerequisites and exclusive ownership in docs/allaloud/architecture/work-packages.csv.
- [ ] Implement only assigned scope using contract-implementation.md; preserve legacy adapters and corpus.
- [ ] Run every applicable concrete case and distinct source obligation in acceptance.md; record exact result per provider.
- [ ] Verify rollback, performance and privacy gates; no unsupported feature counts as pass.
