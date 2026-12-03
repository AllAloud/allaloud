## Context
See docs/allaloud/architecture/baseline.md and contracts.md. Windows x64/ARM64 and Mac ARM64 pilots differ in evidence. Linux capability-gated.

## Goals / Non-Goals
Qualify actual native access with explicit limitations. No independent semantic implementation, no unsupported security bypass.

## Decisions
Use exact SHA/OS/provider/app/architecture and task IDs. Separate permission readiness, physical input, native action effects, acoustic/tactile output, independent user acceptance. Retain existing Windows lab and Mac native foundation changes; this follow-on owns evidence gates only. Public API documentation and independently authored synthetic fixtures only.

## Dependencies
Shared contracts, runtime safety, native foundation, Windows lab, output policy; text/document and Braille only for corresponding claims.

## Risks and rollback
Physical hardware missing, hosted runner interference, protected surfaces unavailable. Block rather than weaken assertions. Roll back to prior accepted package; keep incumbent reader available. Follow safety-performance.md budgets.

## Canonical implementation boundaries
The normative detailed interface, budget and migration decisions are in docs/allaloud/architecture/contract-implementation.md, contracts.md, safety-performance.md, work-packages.csv and qualification-protocol.md. Follow the concrete acceptance.md for this change; do not redefine shared ports or duplicate existing runtime implementation.
