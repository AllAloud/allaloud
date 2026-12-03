## Context
Native AOM and shared model exist, but numeric buffer IDs and provider-specific properties do not establish portable object lifetimes. Retain native bridges and existing AOM.

## Goals / Non-Goals
Retain working inherited behavior and native provider ownership. Do not alter corpus, existing active changes or other worktrees as part of specification. No mandatory external inference.

## Decisions
Add versioned portable identity and capability metadata via adapters around AomNode/FocusEvent; native reference stays in provider owner; preserve legacy replay representation. Bound relationship traversal and revalidate target before native action. Separate absence, unknown, unsupported and false. Measure native query count and tail latency; do not add synchronous hook queries.

## Risks / Trade-offs
Potential reference regressions, incompatible native provider assumptions and increased hot-path work. Version contracts; use explicit unsupported states; preserve offline use, least privilege, bounded work and independent recovery. No claims based solely on source or replay.

## Dependencies
Windows stabilization and B1 interface reconciliation; no provider replacement.

## Acceptance and rollback
Provider lifetime/reuse, unknown state and cyclic relationship fixtures; native action result checks in x64/ARM64 and scoped Mac/Linux pilots; parity unchanged.
Use agreed reference-machine thresholds and native gates in docs/allaloud/architecture/implementation-waves.md. Keep existing implementation available until independently accepted. Revert the change if it regresses access, safety or evidence integrity.

## Chief reconciliation
Normative decisions and migration: docs/allaloud/architecture/contracts.md; safety/performance: safety-performance.md; exact baseline and dependencies: baseline.md and implementation-waves.md in the same directory. Preserve prior interfaces and fallback until accepted; no native or shared rewrites outside owner scope.

## Canonical implementation boundaries
The normative detailed interface, budget and migration decisions are in docs/allaloud/architecture/contract-implementation.md, contracts.md, safety-performance.md, work-packages.csv and qualification-protocol.md. Follow the concrete acceptance.md for this change; do not redefine shared ports or duplicate existing runtime implementation.
