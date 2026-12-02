# macOS native foundation — implementation evidence

OpenSpec: `implement-macos-native-foundation`.
Base: `441906e18811c320589a0016503ab18506bfb10a`.

## Architecture and provenance

The new `okur-macos` platform crate implements the existing runtime ports;
`okur/src/macos.rs` supplies lifecycle, preflight and startup. The shared
engine, command semantics, settings, and native-control announcement code
are not forked. The vendored MIT xa11y AX layer is extended with a narrow
focus session using its exception-safe primitives and role mapping.
The generic xa11y provider requires screen recording on some OS versions;
the focus-only reader deliberately does not request it. Actual AX
availability on macOS 26 still needs testing.

The session has one owner, bounded AX messaging (150 ms per call, not a
whole-snapshot deadline), optional per-app observer registration and a
poll fallback. It compares focus and window objects again before emitting
a sample. It uses only minimal attributes; editable content is deliberately
not collected. No raw AX dump, external inference, key logging or screenshot
capture. The event tap handles only four explicit chords and returns
immediately; a bounded queue dispatches into the shared engine on a
separate thread. Unknown/busy keys pass through, tap disablement exits
instead of retrying, and signals provide an independent exit. The native
AVSpeechSynthesizer is confined to a worker and run loop, with a bounded
queue and prioritized interruption. Actual output and interruption
latency must be measured on a real Mac.

Sources: existing Apache-2.0 AllAloud and MIT xa11y code and public Apple
documentation only. No TurnOver source was imported, and no license
transition or other agents' shared-runtime edits were undertaken.
The temporary chord profile is a local, reversible choice pending
conflict testing with users and VoiceOver.

Public API references:
- https://developer.apple.com/documentation/applicationservices/axuielement_h
- https://developer.apple.com/documentation/applicationservices/1459345-axuielementsetmessagingtimeout
- https://developer.apple.com/documentation/coregraphics/cgevent
- https://developer.apple.com/documentation/avfaudio/avspeechsynthesizer

## Evidence and status

- 2026-12-03, aiserver Linux target: `cargo fmt --all --check` and
  `git diff --check` passed. `cargo metadata --locked --offline --no-deps`
  passed. `openspec validate implement-macos-native-foundation --strict`
  passed. `cargo test --locked --offline -p okur-macos --lib`: 4 passed,
  0 failed. `cargo clippy --locked --offline -p okur-macos --all-targets
  --all-features -- -D warnings -D clippy::indexing_slicing
  -D clippy::string_slice`: passed. Native-only modules are excluded from
  these Linux builds; no full workspace or live parity result is asserted.
- Portable fixture tests are synthetic deterministic models, not recorded
  live AX data.
- Native ARM64 compilation, strict lint, packaging and executable smoke are
  configured in macos-native.yml; CI results must be checked per commit.
  GitHub connector rejected blob and branch creation (HTTP 403); the
  server service account has no GitHub login. No native workflow has run.
  The local commit is preserved in a transferable Git bundle.
- Physical hardware is unavailable in this agent session. No claim of audible
  speech, real AX focus or interception, permission recovery or performance.
- A separate server worktree was created outside the other agents' worktrees.
  No proprietary code, private strategy, or captured personal content is committed.

## Next milestones

1. Make native compile/lint/test green, including the actual ObjC linker path.
2. Run physical protocol in tests/macos/VALIDATION.md. Resolve TCC identity,
   event ordering, stale focus races, speech run-loop and recovery issues.
3. Add AX actions and bounded caret ranges, UTF-16 conversion, selection,
   text/typing feedback without password capture. Implement familiar optional
   modifier profiles rather than broad keyboard interception.
4. Build synthetic Safari/Chromium document fixtures and a platform-neutral
   AOM conversion. Reuse the shared virtual buffer after validating tree
   lifetimes, dynamic updates and navigation.
5. Record synthetic live AX traces, cross-platform fixture replay and
   p50/p95/p99 key/focus-to-audible latencies. Complete actual Mac acceptance
   before archiving OpenSpec or presenting as a supported platform.
