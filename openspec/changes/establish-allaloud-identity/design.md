## Context
Initial audit at 19be9d24. Findings F11,F12. Pending approval.

## Goals / Non-Goals
Deliver Independent identity with safe distribution; no unrelated refactor or unsupported platform claims.

## Decisions
Inventory name/manifest/registry/config/help/catalog/CI; do not globally replace historical evidence. Depends on packaging and recovery gates.

## Risks / Trade-offs
Native OS behavior and timing require direct tests; do not silently treat missing evidence as success. Preserve reference corpus and rollback via isolated commits. Record measured performance, privacy and licensing implications.

## Canonical implementation boundaries
The normative detailed interface, budget and migration decisions are in docs/allaloud/architecture/contract-implementation.md, contracts.md, safety-performance.md, work-packages.csv and qualification-protocol.md. Follow the concrete acceptance.md for this change; do not redefine shared ports or duplicate existing runtime implementation.
