## Context
Existing built-in adaptations and Windows native validation lab are useful, but passing synthetic widgets does not establish supported daily app workflows. This change owns cross-platform task contracts, not lab infrastructure, BlindBase-only fixtures or the extension runtime.

## Decisions
Use actual task and native-effect assertions independent of speech. Preserve built-in app modules; scope any correction to app/provider/version and compare before/after. Reuse existing lab for synthetic fixtures; private/paid app testing local with consent. Avoid declaring application-wide support from a single task. Prioritize shell, browser, editor/terminal then Office and communications; legacy providers explicitly separate.

## Dependencies
Semantic identity, command, text/review and document contracts; existing validation lab and BlindBase integration. Native Mac/Linux scope only when platform pilot qualifies.

## Risks and acceptance
Use existing Windows lab and independent native Mac/Linux task runs after platform qualification; local Office/communication/legacy trials only with consent; synthetic fixtures for target-change and protected content; preserve existing BlindBase gate.
Use measured performance and recovery budgets agreed with platform owners, no weakening existing evidence. Roll back failed changes. No use of restricted source or incompatible licenses.

## Chief reconciliation
Normative decisions and migration: docs/allaloud/architecture/contracts.md; safety/performance: safety-performance.md; exact baseline and dependencies: baseline.md and implementation-waves.md in the same directory. Preserve prior interfaces and fallback until accepted; no native or shared rewrites outside owner scope.

## Canonical implementation boundaries
The normative detailed interface, budget and migration decisions are in docs/allaloud/architecture/contract-implementation.md, contracts.md, safety-performance.md, work-packages.csv and qualification-protocol.md. Follow the concrete acceptance.md for this change; do not redefine shared ports or duplicate existing runtime implementation.
