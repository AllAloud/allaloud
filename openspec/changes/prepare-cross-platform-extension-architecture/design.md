## Context
Initial audit at 19be9d24. Findings F10,F11,F12. Pending approval.

## Goals / Non-Goals
Deliver Offline capability-scoped profiles; no unrelated refactor or unsupported platform claims.

## Decisions
Audit existing app policy, version schemas and threat model; declarative first, WASM/MCP deferred pending capability and privacy review.

## Risks / Trade-offs
Native OS behavior and timing require direct tests; do not silently treat missing evidence as success. Preserve reference corpus and rollback via isolated commits. Record measured performance, privacy and licensing implications.
