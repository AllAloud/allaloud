## Context
Initial audit at 19be9d24. Findings F15. Pending approval.

## Goals / Non-Goals
Deliver Synthetic accessible chess integration; no unrelated refactor or unsupported platform claims.

## Decisions
Use public synthetic Tauri/WebView-like fixture; private actual app checks only with owner approval. Depends on Windows validation lab.

## Risks / Trade-offs
Native OS behavior and timing require direct tests; do not silently treat missing evidence as success. Preserve reference corpus and rollback via isolated commits. Record measured performance, privacy and licensing implications.
