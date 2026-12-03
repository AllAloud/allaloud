## Context
TextContext, VirtualCursor, native editing and screen review exist; provider coordinates and cursor lifetimes are not uniformly portable.

## Goals / Non-Goals
Retain working inherited behavior and native provider ownership. Do not alter corpus, existing active changes or other worktrees as part of specification. No mandatory external inference.

## Decisions
Use revision-tagged ranges and explicit coordinate units; adapters translate native ranges to shared semantic positions and report unsupported units. Grapheme, word and bidi behavior independently authored; preserve provider-native line layout. Keep focus/caret/review/document/read-all anchors distinct; read-all markers scoped to session. Avoid full-document read on key path.

## Risks / Trade-offs
Potential reference regressions, incompatible native provider assumptions and increased hot-path work. Version contracts; use explicit unsupported states; preserve offline use, least privilege, bounded work and independent recovery. No claims based solely on source or replay.

## Dependencies
Semantic accessibility contracts; semantic event arbitration; coordinate command profile requirements.

## Acceptance and rollback
Unicode/IME/bidi and layout fixtures, native selection round trip, stale multi-tab action, read-all cancellation and existing replay preservation.
Use agreed reference-machine thresholds and native gates in docs/allaloud/architecture/implementation-waves.md. Keep existing implementation available until independently accepted. Revert the change if it regresses access, safety or evidence integrity.

## Chief reconciliation
Normative decisions and migration: docs/allaloud/architecture/contracts.md; safety/performance: safety-performance.md; exact baseline and dependencies: baseline.md and implementation-waves.md in the same directory. Preserve prior interfaces and fallback until accepted; no native or shared rewrites outside owner scope.

## Canonical implementation boundaries
The normative detailed interface, budget and migration decisions are in docs/allaloud/architecture/contract-implementation.md, contracts.md, safety-performance.md, work-packages.csv and qualification-protocol.md. Follow the concrete acceptance.md for this change; do not redefine shared ports or duplicate existing runtime implementation.
