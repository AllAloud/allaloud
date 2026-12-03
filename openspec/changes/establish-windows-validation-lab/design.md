## Context
Initial audit at 19be9d24. Findings F01,F02,F03,F06,F07,F08,F14,F15. Pending approval.

## Goals / Non-Goals
Deliver Independent native validation stages; no unrelated refactor or unsupported platform claims.

## Decisions
Diagnose x64 link and ARM64 readiness before engine changes. Split build/replay/live/packaging; explicit portable gates, read-only permissions, synthetic logs.

## Risks / Trade-offs
Native OS behavior and timing require direct tests; do not silently treat missing evidence as success. Preserve reference corpus and rollback via isolated commits. Record measured performance, privacy and licensing implications.

## Canonical implementation boundaries
The normative detailed interface, budget and migration decisions are in docs/allaloud/architecture/contract-implementation.md, contracts.md, safety-performance.md, work-packages.csv and qualification-protocol.md. Follow the concrete acceptance.md for this change; do not redefine shared ports or duplicate existing runtime implementation.
