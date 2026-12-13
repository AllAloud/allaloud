# Evaluate accessible cross-platform UI renderer

## Why
Founder-approved direction, 2026-12-13: preserve the shared Rust settings
model and independent helper process, retain native Windows controls
through the first usable beta, improve UX independently of renderer.
GTK4 remains the existing Linux renderer. macOS has no implemented
settings renderer at inspected 83ac403f. Compare native AppKit against
GPUI Kit (and credible alternatives if justified) before substantial
macOS settings-renderer investment. Do not initiate migration now.

## What changes
- Establish a deferred comparative research change, not a dependency or
  production renderer migration.
- Prototype the same representative settings flow through the existing
  model/protocol in separate, unprivileged helper processes.
- Retain native emergency/recovery surface and independent stop even if
  another main renderer eventually qualifies.
- Require actual incumbent screen-reader, keyboard, low-vision, RTL,
  reliability, portability and maintenance evidence before selection.

## Capabilities

### New Capabilities
- accessible-ui-renderer-evaluation: comparative evidence and adoption gate.

### Modified Capabilities
- None. Existing accessible configuration, native UI, multilingual and
  independent recovery obligations remain unchanged.

## Impact
No runtime changes, new dependencies, platform access, expensive CI or
release authorization in this proposal. Research activation is a later
D0 milestone; it is not a prerequisite of the current Windows preview.
