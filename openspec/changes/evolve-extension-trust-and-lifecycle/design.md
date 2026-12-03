## Context
The existing declarative profile pilot is intentionally narrow. A mature extension ecosystem needs explicit lifecycle, trust, scoped tooling and permissions after that pilot is validated. This change does not implement or replace the pilot.

## Decisions
Declare version, app/provider scope and capabilities; deterministic conflict policy and safe disable. Verify integrity/provenance separately from behavioral trust; validate extraction and compatibility, rollback atomically, revoke and cancel pending effects. No mandatory catalog, AI, network or programmable runtime. Optional local authenticated inspection/replay with explicit session scope; actions separately authorized. Consider scripting only after measured declarative limits, reviewed isolation and permission model; no arbitrary native handles.

## Dependencies
Existing prepare-cross-platform-extension-architecture declarative pilot, semantic identity/actions, command profile registry, event cancellation and privacy. Optional external speech/controller shares explicit capabilities; no public SDK ABI commitment before approval.

## Risks and acceptance
Independent manifest/profile fixtures, safe extraction and invalid updates, permission/revocation, command conflict, bounded failure, privacy canaries and replay, offline core regression; no executable plugin before threat review.
Use measured performance and recovery budgets agreed with platform owners, no weakening existing evidence. Roll back failed changes. No use of restricted source or incompatible licenses.

## Chief reconciliation
Normative decisions and migration: docs/allaloud/architecture/contracts.md; safety/performance: safety-performance.md; exact baseline and dependencies: baseline.md and implementation-waves.md in the same directory. Preserve prior interfaces and fallback until accepted; no native or shared rewrites outside owner scope.

## Canonical implementation boundaries
The normative detailed interface, budget and migration decisions are in docs/allaloud/architecture/contract-implementation.md, contracts.md, safety-performance.md, work-packages.csv and qualification-protocol.md. Follow the concrete acceptance.md for this change; do not redefine shared ports or duplicate existing runtime implementation.
