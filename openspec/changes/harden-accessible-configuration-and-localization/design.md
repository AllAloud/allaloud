## Context
SettingsLayers, messages catalog and native settings UI exist; portable accessible profile changes, rollback and locale correctness require contract.

## Goals / Non-Goals
Retain working inherited behavior and native provider ownership. Do not alter corpus, existing active changes or other worktrees as part of specification. No mandatory external inference.

## Decisions
Retain settings layers and message catalog; version schema and migration, validate transaction before apply, last-good atomic persistence, profile snapshots with scope. Separate language-independent semantic command identifiers from labels, native UI adapters. No forced changes to existing reader, autostart or permissions. Redacted diagnostics accessible before export.

## Risks / Trade-offs
Potential reference regressions, incompatible native provider assumptions and increased hot-path work. Version contracts; use explicit unsupported states; preserve offline use, least privilege, bounded work and independent recovery. No claims based solely on source or replay.

## Dependencies
Command registry, text/locale and semantic output policy; existing Windows stabilization, identity/packaging and Mac settings work.

## Acceptance and rollback
Native keyboard-only settings, corrupted config recovery, migration/rollback, profile collision and queued output, mixed-script locales and protected canary.
Use agreed reference-machine thresholds and native gates in docs/allaloud/architecture/implementation-waves.md. Keep existing implementation available until independently accepted. Revert the change if it regresses access, safety or evidence integrity.

## Chief reconciliation
Normative decisions and migration: docs/allaloud/architecture/contracts.md; safety/performance: safety-performance.md; exact baseline and dependencies: baseline.md and implementation-waves.md in the same directory. Preserve prior interfaces and fallback until accepted; no native or shared rewrites outside owner scope.

## Canonical implementation boundaries
The normative detailed interface, budget and migration decisions are in docs/allaloud/architecture/contract-implementation.md, contracts.md, safety-performance.md, work-packages.csv and qualification-protocol.md. Follow the concrete acceptance.md for this change; do not redefine shared ports or duplicate existing runtime implementation.
