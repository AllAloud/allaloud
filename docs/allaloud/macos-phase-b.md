# macOS native foundation — phase B handoff, 2026-12-03

Baseline 81ac4f7bf01cc3824f73473f27d3ce03a1d6c73f. Apache-2.0 retained.
See macos-permissive-reuse.md for pinned Vosh and xa11y review.
No shared engine/runtime API edits, no GPL source, no private strategy publication.

## Implementation
- Scoped opt-in TextEdit/synthetic AppKit text collection uses AXTextArea,
  AXNumberOfCharacters, AXValue, AXSelectedTextRange with size/identity/range
  guards and UTF-16-to-Unicode-scalar conversion. 16,384 UTF-16-unit cap.
- Shared engine gets Focus, FieldText and requested TextContext events.
  Native left/right/up/down, Option+horizontal, Shift selection and deletion
  are observed only in the text pilot; the real input is always forwarded.
  The shared engine handles feedback; no native key injection or raw printable
  character capture. Caret requests coalesce, wait briefly for OS processing,
  and are tagged with a freshness epoch. Native event ordering remains unproven.
- Explicit reading commands use existing engine bindings. Secure Event Input
  checks and app bundle allowlist restrict the pilot. No persistent settings,
  login helper or VoiceOver modification. Raw text may enter in-process engine
  speech state: do not enable debug/speech logs for actual documents.
- Explicit observer-source removal on the owner run loop. Vosh's design
  principle informed review, not source reuse; no code copied.
- Added native fixture, browser fixture, lab probe and CI packaging steps.
  Probe emits role, generation, secure flag, caret offset and sample duration;
  no labels, values, title or text. Reported percentiles measure AX snapshot
  collection, not actual speech onset or key-to-audio latency.
- Browser fixture only: no native document acquisition or virtual cursor wiring yet.

## Eight-capability gate (all real Mac verification outstanding)
| Capability | Implementation / portable evidence | Remaining |
|---|---|---|
| xa11y/runtime | native source candidate, shared focus mapping tests | native build and actual focus |
| speech / interruption | native speech adapter and queue test | audible output, interruption timing |
| keyboard / stop | exact chord & edit semantic tests | event tap, TCC, secure input, recovery |
| focus/app switch | AX source candidate | rapid switching and missed/duplicate output |
| TextEdit character/word/line | scoped text bridge & UTF-16 tests | native behavior, graphemes, wrapped lines, echo |
| Finder/Terminal/BlindBase | focus adapter only | task-based acceptance |
| browser headings/links | synthetic HTML only | AX acquisition, AOM, browse/focus |
| recovery | bounded calls, fail-open design and queue guard | provider failure injection, sleep/wake, actual recovery |

Dependencies: existing Rust crates, MIT xa11y and public Apple frameworks
(ApplicationServices, CoreGraphics, Foundation, AVFoundation, AppKit, Carbon).
No new third-party runtime dependencies. Native target verification,
comparative measurements, stable bundle identity and complete laboratory remain
blocking gates. No claims of demonstrated Mac functionality.

Known limitations: polling and individual AX calls can miss rapid edits;
text reads are whole small documents, not native parameterized range retrieval;
selection direction initially assumes end and shared engine infers changes;
Unicode scalar offsets are not grapheme clusters; no arbitrary typing echo,
native object activation, browser traversal or fault-injection harness.
No verified effort-hours or real performance measurements; record wall-clock
and sample counts separately when the lab runs.

## Verified server gates
Linux host: cargo fmt --all --check, git diff --check, strict OpenSpec
validation, shell syntax checks, locked offline okur-macos all-target tests
(8 passed, 0 failed), strict Clippy on Linux target passed.
Includes real shared-engine replay of synthetic character/word/line and
caret movement, but no native OS execution. Native code and lab fixture
compilation remain unverified. No full-workspace or parity claim.

## Native CI stabilization and stricter fixture gate
- The initial Apple Silicon CI run 46999059794 reached Clippy and failed on
  an inherited xa11y unreachable! fallback. Replaced it with a nonmatching
  selector result; no lint suppression.
- A fixture scenario drives only its own AppKit controls. The probe accepts
  the scenario only if the button, both checkbox states, secure-field
  redaction, caret offsets 0/6 and selection 6..10 are observed. An incomplete
  scenario or privacy violation fails. Permission denial returns 77.
- Portable adapter/replay/evidence tests: 9 passed, 0 failed; Linux-target
  strict Clippy passed. Native fixture execution has not yet been verified.
- CI now attempts the scenario only when the probe has AX authorization,
  writes structural diagnostics and distinguishes permission blocks.
