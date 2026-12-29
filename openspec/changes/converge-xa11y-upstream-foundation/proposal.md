## Why

AllAloud has meaningful native implementation distributed across divergent engineering branches, while the default branch still vendors modified xa11y 0.15.2. Reconcile only admissible pieces on one implementation line, adopting upstream 0.17.2 before considering another framework or fork. The next milestone is actual integrated ordinary-reader behavior, not another synthetic-only preview.

## What Changes

- Adopt [ADR 001](../../adr/001-xa11y-upstream-first.md); inventory all five official registry packages and compare current/reviewed vendor changes to released APIs.
- Establish an independently reviewed source and capability admission map. Keep tested common/runtime policy and platform adapters where justified; replace only what upstream supports, with a tracked minimal patch exception under owner approval.
- Use version-coherent in-process adapters, bounded event/permission/lifecycle contracts, actual Windows then macOS vertical slices, and same-workload native evidence.
- Reuse existing scripts and fixtures, with new tests only for actual uncovered requirements. Deliver exact dependency graph, source and native receipts, update-check mechanism, and rollback criteria.

## Capabilities

### New Capabilities
- `upstream-accessibility-foundation`: Registry-first dependency, provenance, shared safety and native acceptance contracts.

### Modified Capabilities
None in this delta; existing runtime, accessibility and privacy requirements remain applicable and must be mapped to evidence.

## Impact

Rust workspace dependency graph, existing xa11y vendor delta, native ports and runtime ownership boundaries; no public API or behavioral regression silently accepted. Windows x64/ARM64 and macOS Apple Silicon; Linux compile/compatibility only. No new network services, permission expansion, released packaging, automatic upstream merges or broad refactor. Fork and upstream contact each require separate owner authorization. See [status](../../../docs/allaloud/engineering-status.md) and [roadmap](../../../docs/allaloud/roadmap.md).
