## Context
Existing Command enum, keyboard layouts and Mac chord pilot provide foundation; portable context resolution and safe profile behavior require explicit contract.

## Goals / Non-Goals
Retain working inherited behavior and native provider ownership. Do not alter corpus, existing active changes or other worktrees as part of specification. No mandatory external inference.

## Decisions
Retain current command enum and JAWS mappings. Define stable semantic IDs independent of physical gestures, registry, deterministic scope precedence and editable profiles. Native hook pairs down/up/repeat only after accepted command, sees bounded fresh context, defaults forward on unknown. Native OS/IME ownership and emergency independent. No raw printable logs or synchronous queries.

## Risks / Trade-offs
Potential reference regressions, incompatible native provider assumptions and increased hot-path work. Version contracts; use explicit unsupported states; preserve offline use, least privilege, bounded work and independent recovery. No claims based solely on source or replay.

## Dependencies
Semantic accessibility and event arbitration; B1 keyboard contract.

## Acceptance and rollback
Keyboard pairing unit fixtures, native key effects, address bar/IME and layout matrix, hook coexistence synthetic tests; compare current JAWS replay.
Use agreed reference-machine thresholds and native gates in docs/allaloud/architecture/implementation-waves.md. Keep existing implementation available until independently accepted. Revert the change if it regresses access, safety or evidence integrity.

## Chief reconciliation
Normative decisions and migration: docs/allaloud/architecture/contracts.md; safety/performance: safety-performance.md; exact baseline and dependencies: baseline.md and implementation-waves.md in the same directory. Preserve prior interfaces and fallback until accepted; no native or shared rewrites outside owner scope.

## Canonical implementation boundaries
The normative detailed interface, budget and migration decisions are in docs/allaloud/architecture/contract-implementation.md, contracts.md, safety-performance.md, work-packages.csv and qualification-protocol.md. Follow the concrete acceptance.md for this change; do not redefine shared ports or duplicate existing runtime implementation.
