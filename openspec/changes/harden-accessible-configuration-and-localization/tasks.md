## 1. Reconciliation and contract
- [ ] Review a7, 02 and B1 snapshots with owners; resolve dependencies and agree public contract without changing legacy replay.
- [ ] Map relevant B2 primary and supplementary acceptance IDs to independently authored tests and explicit unsupported capabilities.
- [ ] Ratify measurable latency/recovery budgets with platform owners; record baseline evidence.

## 2. Implementation (only after approval)
- [ ] Implement smallest shared/native adapter slice preserving existing subsystem and safety behavior.
- [ ] Add bounded cancellation, protected-content and failure-path assertions; no mandatory network or AI.
- [ ] Add independently testable fixture and diagnostics; document scope and rollback.

## 3. Acceptance
- [ ] Native keyboard-only settings, corrupted config recovery, migration/rollback, profile collision and queued output, mixed-script locales and protected canary.
- [ ] Run cargo fmt --all --check, repository Clippy command, cargo test --workspace and applicable platform/parity/invariant gates; record blocked/manual outcomes explicitly.
- [ ] Validate with openspec validate --all --strict; retain existing expected reference evidence.
- [ ] Obtain independent native/real-user acceptance as appropriate, and chief architecture approval before archive.

## Chief acceptance additions
- [ ] Run concrete added scenarios on applicable native providers and portable fixtures; record exact SHA and pass/fail/blocked.
- [ ] Verify contract compatibility, rollback, performance budgets and safety invariants; do not count unsupported as success.

## Chief implementation and acceptance gate
- [ ] Confirm stage prerequisites and exclusive ownership in docs/allaloud/architecture/work-packages.csv.
- [ ] Implement only assigned scope using contract-implementation.md; preserve legacy adapters and corpus.
- [ ] Run every applicable concrete case and distinct source obligation in acceptance.md; record exact result per provider.
- [ ] Verify rollback, performance and privacy gates; no unsupported feature counts as pass.

## Owner-mandated Windows alpha GUI gate
- [ ] Native Settings Center dedicated layout; dynamic panes, search, focus, footer, long-page scrolling and small work-area reflow.
- [ ] Review actual synthetic native renderer screenshots and geometry on hosted x64/ARM64; record measured DPI and exact executable/source identities. No screenshots of personal desktops.
- [ ] Verify real reader UI integration, high contrast, 100/125/150/200% scaling, keyboard-only, JAWS/NVDA/Narrator interoperability and accessible recovery. Unavailable environments stay blocked.
- [ ] Required post-alpha native dark theme, system/light/dark preference and contrast/keyboard/AT qualification (not first-alpha release blocker).
- [ ] Record owner ADR-14 supersession of cross-platform GUI framework evaluation; no framework implementation unless reopened by separate owner decision.
