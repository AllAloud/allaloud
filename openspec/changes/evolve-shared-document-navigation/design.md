## Context
Okur already owns VirtualBuffer, VirtualCursor and shared web mapping; Mac browser acquisition not wired. Reuse instead of duplicate.

## Goals / Non-Goals
Retain working inherited behavior and native provider ownership. Do not alter corpus, existing active changes or other worktrees as part of specification. No mandatory external inference.

## Decisions
Extend existing AOM/VirtualBuffer adapters with document identity, partial completeness, stable provider anchor and incremental revisions. Preserve indexes and off-engine builds; invalidate stale generations. Context-aware browse/focus, native app controls forwarded. Document-specific unsupported capability explicit. Benchmark large documents and dynamic updates.

## Risks / Trade-offs
Potential reference regressions, incompatible native provider assumptions and increased hot-path work. Version contracts; use explicit unsupported states; preserve offline use, least privilege, bounded work and independent recovery. No claims based solely on source or replay.

## Dependencies
Semantic identity and events; command and text contracts; platform native acquisition; validation lab.

## Acceptance and rollback
Independent browser fixtures per Firefox/Chromium/Edge/webview provider, dynamic revisions, editable modes, tables and native effect. Mac browser acquisition is B1 dependency, not assumed done.
Use agreed reference-machine thresholds and native gates in docs/allaloud/architecture/implementation-waves.md. Keep existing implementation available until independently accepted. Revert the change if it regresses access, safety or evidence integrity.

## Chief reconciliation
Normative decisions and migration: docs/allaloud/architecture/contracts.md; safety/performance: safety-performance.md; exact baseline and dependencies: baseline.md and implementation-waves.md in the same directory. Preserve prior interfaces and fallback until accepted; no native or shared rewrites outside owner scope.

## Canonical implementation boundaries
The normative detailed interface, budget and migration decisions are in docs/allaloud/architecture/contract-implementation.md, contracts.md, safety-performance.md, work-packages.csv and qualification-protocol.md. Follow the concrete acceptance.md for this change; do not redefine shared ports or duplicate existing runtime implementation.

## D0 binding large-document correction

Follow docs/allaloud/architecture/bounded-document-publication.md (DOC-P01).
It extends the existing partial document contract with bounded acquisition,
credit-based incremental transfer, scoped atomic publication and resident
resource accounting. The narrow correction is authorized ahead of the
broader W3-WEB release; all normal native/output prerequisites still apply.
