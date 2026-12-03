## Context
Initial audit at 19be9d24. Findings F10,F11,F12. Pending approval.

## Goals / Non-Goals
Deliver Offline capability-scoped profiles; no unrelated refactor or unsupported platform claims.

## Decisions
Audit existing app policy, version schemas and threat model; declarative first, WASM/MCP deferred pending capability and privacy review.

## Risks / Trade-offs
Native OS behavior and timing require direct tests; do not silently treat missing evidence as success. Preserve reference corpus and rollback via isolated commits. Record measured performance, privacy and licensing implications.

## Canonical implementation boundaries
The normative detailed interface, budget and migration decisions are in docs/allaloud/architecture/contract-implementation.md, contracts.md, safety-performance.md, work-packages.csv and qualification-protocol.md. Follow the concrete acceptance.md for this change; do not redefine shared ports or duplicate existing runtime implementation.
