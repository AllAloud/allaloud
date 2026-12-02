## Context
Initial audit at 19be9d24. Findings F09,F12. Founder authorized this change. See docs/allaloud/macos-foundation.md for implementation and evidence boundaries.

## Goals / Non-Goals
Deliver Native macOS vertical slice; no unrelated refactor or unsupported platform claims.

## Decisions
Use xa11y AX layer and shared host ports; native AXObserver, CGEventTap and speech adapter. No secure-input bypass, no full browser or Office parity claim.

## Risks / Trade-offs
Native OS behavior and timing require direct tests; do not silently treat missing evidence as success. Preserve reference corpus and rollback via isolated commits. Record measured performance, privacy and licensing implications.
