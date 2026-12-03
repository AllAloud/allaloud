## Context
Initial audit at 19be9d24. Findings F09,F12. Founder authorized this change. See docs/allaloud/macos-foundation.md for implementation and evidence boundaries.

## Goals / Non-Goals
Deliver Native macOS vertical slice; no unrelated refactor or unsupported platform claims.

## Decisions
Use xa11y AX layer and shared host ports; native AXObserver, CGEventTap and speech adapter. No secure-input bypass, no full browser or Office parity claim.

## Risks / Trade-offs
Native OS behavior and timing require direct tests; do not silently treat missing evidence as success. Preserve reference corpus and rollback via isolated commits. Record measured performance, privacy and licensing implications.


### Founder decision — Rust-first native architecture (2026-12-03)

Rust owns the native runtime: host, event and keyboard state, command dispatch,
speech queue and progression, lifecycle, object navigation, virtual buffer,
configuration, tests and diagnostics. Prefer direct public Apple C APIs and
objc2 framework bindings, using existing xa11y acquisition and ownership
infrastructure. Do not build a second engine or introduce Swift by default.

Use feature-minimal target-specific dependencies; no redundant parallel native
stacks. Preserve explicit ownership, CoreFoundation retain/release rules,
main-thread affinity, autorelease pools, callback lifetime, bounded work,
secure-input pass-through and independent shutdown. Native Objective-C bridges
are allowed when they are the safer interoperable boundary, especially
@try/@catch around misbehaving AX/CF objects, native callbacks, or proven speech
interoperability. objc2 alone does not guarantee exception containment.
Never convert foreign exceptions into fatal Rust panics in production.

See docs/allaloud/macos-rust-first.md for the framework decisions, migration
sequence, Vosh candidates, provenance and native acceptance gates. Migrate
incrementally against the known-good native runtime; no broad rewrite for
language purity. Swift requires a specific written gap, direct-binding
alternative, measured reliability/maintenance evidence, and founder approval
before any Swift source, runtime or build dependency enters production.

## Canonical implementation boundaries
The normative detailed interface, budget and migration decisions are in docs/allaloud/architecture/contract-implementation.md, contracts.md, safety-performance.md, work-packages.csv and qualification-protocol.md. Follow the concrete acceptance.md for this change; do not redefine shared ports or duplicate existing runtime implementation.
