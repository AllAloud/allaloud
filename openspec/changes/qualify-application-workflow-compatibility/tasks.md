## 1. Reconcile
- [ ] Review existing pilot/lab and relevant B2 requirements; agree scope with owners and founder before implementation.
- [ ] Map each applicable primary and supplementary acceptance scenario to independent fixtures and native task tests.
- [ ] Review licensing, permission boundaries, performance baseline and rollback strategy.

## 2. Implement approved slice
- [ ] Implement scoped capability and diagnostics without replacing existing core or native lab.
- [ ] Add fault, privacy and safety regression tests; keep optional services independent.

## 3. Verify
- [ ] Use existing Windows lab and independent native Mac/Linux task runs after platform qualification; local Office/communication/legacy trials only with consent; synthetic fixtures for target-change and protected content; preserve existing BlindBase gate.
- [ ] Run repository format, Clippy, workspace, native, parity and invariant gates where applicable; document blocked and manual gates.
- [ ] Run openspec validate --all --strict and obtain acceptance before archive.

## Chief acceptance additions
- [ ] Run concrete added scenarios on applicable native providers and portable fixtures; record exact SHA and pass/fail/blocked.
- [ ] Verify contract compatibility, rollback, performance budgets and safety invariants; do not count unsupported as success.

## Chief implementation and acceptance gate
- [ ] Confirm stage prerequisites and exclusive ownership in docs/allaloud/architecture/work-packages.csv.
- [ ] Implement only assigned scope using contract-implementation.md; preserve legacy adapters and corpus.
- [ ] Run every applicable concrete case and distinct source obligation in acceptance.md; record exact result per provider.
- [ ] Verify rollback, performance and privacy gates; no unsupported feature counts as pass.
