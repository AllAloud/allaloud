## Context
Existing typed Announcement and speech worker are valuable; output policy needs scoped priorities, locale and independent channels, not another speech engine.

## Goals / Non-Goals
Retain working inherited behavior and native provider ownership. Do not alter corpus, existing active changes or other worktrees as part of specification. No mandatory external inference.

## Decisions
Extend typed parts, keep legacy reference renderer, render per profile/locale, then schedule output with scope and epoch. Speech policy independent of synth and audio adapter. Prioritize stop, new focus, user-requested repeat and independent urgent alerts; obsolete callback rejected. Native health and fallback explicit. Bounded redacted opt-in history. No external speech controller by default; extension proposal owns optional scoped access.

## Risks / Trade-offs
Potential reference regressions, incompatible native provider assumptions and increased hot-path work. Version contracts; use explicit unsupported states; preserve offline use, least privilege, bounded work and independent recovery. No claims based solely on source or replay.

## Dependencies
Semantic identity and event arbitration; existing natural voices and platform TTS adapters; text/read-all coordination.

## Acceptance and rollback
Existing parity renderer, source facts, scoped priority/interrupt regression, actual acoustic onset/stop tests, device and voice failover, protected canaries. Do not change a7 voice engine choice.
Use agreed reference-machine thresholds and native gates in docs/allaloud/architecture/implementation-waves.md. Keep existing implementation available until independently accepted. Revert the change if it regresses access, safety or evidence integrity.

## Chief reconciliation
Normative decisions and migration: docs/allaloud/architecture/contracts.md; safety/performance: safety-performance.md; exact baseline and dependencies: baseline.md and implementation-waves.md in the same directory. Preserve prior interfaces and fallback until accepted; no native or shared rewrites outside owner scope.

## Canonical implementation boundaries
The normative detailed interface, budget and migration decisions are in docs/allaloud/architecture/contract-implementation.md, contracts.md, safety-performance.md, work-packages.csv and qualification-protocol.md. Follow the concrete acceptance.md for this change; do not redefine shared ports or duplicate existing runtime implementation.
