## Context
Initial audit at 19be9d24. Findings F04,F05,F10,F11,F12,F13,F16. Pending approval.

## Goals / Non-Goals
Deliver Recoverable runtime; no unrelated refactor or unsupported platform claims.

## Decisions
Measure queue depth and latency first. Coalesce only supersedable events; validate modifier release and crash recovery; depends on validation lab diagnostics.

## Risks / Trade-offs
Native OS behavior and timing require direct tests; do not silently treat missing evidence as success. Preserve reference corpus and rollback via isolated commits. Record measured performance, privacy and licensing implications.

## Canonical implementation boundaries
The normative detailed interface, budget and migration decisions are in docs/allaloud/architecture/contract-implementation.md, contracts.md, safety-performance.md, work-packages.csv and qualification-protocol.md. Follow the concrete acceptance.md for this change; do not redefine shared ports or duplicate existing runtime implementation.
