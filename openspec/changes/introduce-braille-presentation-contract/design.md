## Context
Baseline has no established braille output port; mature reader needs independently usable tactile presentation.

## Goals / Non-Goals
Retain working inherited behavior and native provider ownership. Do not alter corpus, existing active changes or other worktrees as part of specification. No mandatory external inference.

## Decisions
Start with portable frame/source map and simulated renderer. Keep translation, presentation and transport separate; no choice of library without provenance/license review. Device capability and ownership negotiated, generation-scoped input/routing, independent speech. Contracted composition and hardware driver separate milestones; advanced graphics deferred.

## Risks / Trade-offs
Potential reference regressions, incompatible native provider assumptions and increased hot-path work. Version contracts; use explicit unsupported states; preserve offline use, least privilege, bounded work and independent recovery. No claims based solely on source or replay.

## Dependencies
Semantic identity, text/review, semantic output; independent B1/native transport and library-license review; braille-user evaluation.

## Acceptance and rollback
Frame and cell mapping unit tests, independent viewer, actual devices by OS/model/transport, reconnect, routing, protected fields. No claims of physical acceptance from simulation.
Use agreed reference-machine thresholds and native gates in docs/allaloud/architecture/implementation-waves.md. Keep existing implementation available until independently accepted. Revert the change if it regresses access, safety or evidence integrity.

## Chief reconciliation
Normative decisions and migration: docs/allaloud/architecture/contracts.md; safety/performance: safety-performance.md; exact baseline and dependencies: baseline.md and implementation-waves.md in the same directory. Preserve prior interfaces and fallback until accepted; no native or shared rewrites outside owner scope.

## Canonical implementation boundaries
The normative detailed interface, budget and migration decisions are in docs/allaloud/architecture/contract-implementation.md, contracts.md, safety-performance.md, work-packages.csv and qualification-protocol.md. Follow the concrete acceptance.md for this change; do not redefine shared ports or duplicate existing runtime implementation.

## W0-BRL-DESIGN feasibility refinement (proposed, owner approval pending)

See docs/allaloud/braille/{technology,architecture,fixtures,handoff}.md. Prioritize louis-rs evaluation with Liblouis C reference/fallback and optional replaceable licensed adapter; initial descriptor-driven USB HID path and independently installed BrlAPI Linux option. Do not assume LGPL static linking or table redistribution is approved. Separate frame preparation, submission, completion, protocol acknowledgement and independently observed tactile output. Current acknowledged frame and conjunctive C0 revision evidence remain required for routing; if hardware cannot prove correlation, routing is unsupported pending architecture review. W0 has no runtime or hardware changes. Existing budgets and acceptance remain authoritative; the proposed preparation metric is distinct from existing acknowledgement metric.
