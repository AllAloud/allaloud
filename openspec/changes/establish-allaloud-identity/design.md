## Context
Initial audit at 19be9d24. Findings F11,F12. Pending approval.

## Goals / Non-Goals
Deliver Independent identity with safe distribution; no unrelated refactor or unsupported platform claims.

## Decisions
Inventory name/manifest/registry/config/help/catalog/CI; do not globally replace historical evidence. Depends on packaging and recovery gates.

## Risks / Trade-offs
Native OS behavior and timing require direct tests; do not silently treat missing evidence as success. Preserve reference corpus and rollback via isolated commits. Record measured performance, privacy and licensing implications.
