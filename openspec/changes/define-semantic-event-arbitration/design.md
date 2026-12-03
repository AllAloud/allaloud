## Context
a7 already bounds ingress and tracks document epochs; user observations indicate possible repeated feedback from multiple sources, not established root cause.

## Goals / Non-Goals
Retain working inherited behavior and native provider ownership. Do not alter corpus, existing active changes or other worktrees as part of specification. No mandatory external inference.

## Decisions
Reuse a7 EventSink, DocumentEpoch and watchdog. Add versioned semantic correlation envelope; track input/action, focus, document and presentation scope separately. Essential ordering preserved. Drop only explicitly replaceable observations, and critical overflow faults fail-open. Correlation evidence includes target identity, state transition and action token; same text or timing alone insufficient. No provider read in hook.

## Risks / Trade-offs
Potential reference regressions, incompatible native provider assumptions and increased hot-path work. Version contracts; use explicit unsupported states; preserve offline use, least privilege, bounded work and independent recovery. No claims based solely on source or replay.

## Dependencies
Semantic accessibility contracts; existing stabilization and validation lab; integrate a7 only after approval.

## Acceptance and rollback
Synthetic chess notation/explorer permutation, delay, repeat and ambiguity tests; console recursion; event storm and stale-action tests; actual BlindBase local comparison only after corrected app; no speculative dedup patch.
Use agreed reference-machine thresholds and native gates in docs/allaloud/architecture/implementation-waves.md. Keep existing implementation available until independently accepted. Revert the change if it regresses access, safety or evidence integrity.

## Chief reconciliation
Normative decisions and migration: docs/allaloud/architecture/contracts.md; safety/performance: safety-performance.md; exact baseline and dependencies: baseline.md and implementation-waves.md in the same directory. Preserve prior interfaces and fallback until accepted; no native or shared rewrites outside owner scope.

## Canonical implementation boundaries
The normative detailed interface, budget and migration decisions are in docs/allaloud/architecture/contract-implementation.md, contracts.md, safety-performance.md, work-packages.csv and qualification-protocol.md. Follow the concrete acceptance.md for this change; do not redefine shared ports or duplicate existing runtime implementation.
