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

## First native ARM64 build — 2026-12-03
Run 47001092373, commit 7ff6750bfcd77c78a01dbc396404428392a92349:
- Native strict Clippy passed; 65 tests passed, 4 ignored.
- Release binaries and AppKit fixture compiled, Mach-O checked and ad-hoc
  signed, executable help/voice listing/doctor smoke passed.
- Artifact 15670023946 (allaloud-experimental-macos-arm64), archive inspected
  after downloading: allaloud, macos-lab, signed validation app, scenario
  script, browser fixture, notices. Archive SHA-256:
  e36ab6e476ef94a15165e488b0e2d7a839377eeb45dbc5623404fd3109246042.
- Overall run FAILED: preflight reported AX/Input Monitoring granted but the
  fixture returned zero focus samples. Do not treat permission as live AX
  acceptance, and do not claim the physical reader works.
- Follow-up: stable per-process AX application roots, LaunchServices fixture
  startup with private PID readiness handshake, delayed initial activation
  check and explicit ARC delegate lifetime. Add structural diagnostics for
  global AX focus, Workspace foreground and direct application focus.
  Root cause not yet confirmed; new native run required.

## Speech progress and bounded native output follow-up
- One outstanding native utterance at a time, with bounded Rust backlog;
  Stop and interruption clear stale speech, pause/resume bypass backlog.
- AVSpeechSynthesizerDelegate tracks native utterance starts by identity,
  returns shared-engine Say All marks, and ignores obsolete utterance
  callbacks. Empty formatted parts progress explicitly without audio.
- Pitch is mapped to AVSpeechUtterance pitchMultiplier. Detect an idle
  synthesizer with a pending callback for five seconds and fail safely.
- Synthetic --speech-smoke requires three ordered start markers, then
  interruption and native idle. It does not measure or verify audible audio.
- Latest Linux-target adapter/queue/replay tests 11 passed, 0 failed and
  strict Clippy passed; native validation of this follow-up is outstanding.
- Decisions: no automatic permission changes, no raw input capture, no
  private document or arbitrary app diagnostic content. Native voice
  enumeration and real keyboard/audio/AX verification remain outstanding.

## Native runtime follow-up: foreground identity and speech thread
Run 47002692787 (78dd3222) passed native lint, unit tests, release compilation,
packaging and executable smoke. Its live fixture and speech gates both failed.
The fixture was actually launched: all 138 samples confirmed NSWorkspace
foreground identity, direct per-app AX focus/window were available, but the
system-wide AX focused PID was unavailable on every sample. No AX sample was
accepted. Native speech produced no start markers and the worker failed.
Follow-up:
- Reconcile system AX and NSWorkspace foreground identities. If one source is
  unavailable, use the other; if both disagree, discard the sample. Resolve
  a fresh per-process AX root and recheck the foreground before subsequent
  focus attribute queries. No application is activated by the reader.
- Native lab distinguishes system-wide unavailability from reconciled focus.
- The actual executable main thread now pumps the native run loop; the
  Rust host and engine run off it, and AVSpeechSynthesizer operations marshal
  to the native main queue. The shared core and bounded speech queue remain
  unchanged. This addresses a plausible delegate delivery problem; native
  evidence is required to determine whether it is sufficient.
- Regression test covers matching, missing and conflicting foreground
  identities. Portable tests 11/11 and strict lint passed; native tests pending.
- Physical audible output, keyboard interaction and desktop acceptance
  remain unverified. Do not classify CI failures as permission skips.

## First fully green native CI — 2026-12-03
Run 47004118760 (a5d735d0): all stages succeeded, including the actual AX
fixture scenario and AVSpeech delegate smoke (not skipped).
- 68 native unit tests passed, four ignored.
- AX: 71 successful samples, four focus generations, no snapshot failures.
  System-wide AX foreground remained unavailable 71/71, but reconciled
  workspace foreground succeeded 71/71. Button, both checkbox states,
  secure redaction, caret 0/6 and selection 6..10 all passed.
- AX snapshot p50 1.354 ms, p95 19.465 ms, p99 158.410 ms, on hosted
  Apple Silicon, synthetic scenario only. Not key-to-audio latency.
- Speech start markers 1, 2, 3 in order; first callback at 535 ms.
  Stop to reported idle 152 ms. No microphone/audio verification.
- Package artifact 15672350120. Physical keyboard, VoiceOver coexistence,
  actual TextEdit and browser acceptance remain open.

## Read-only native window traversal
Added explicit Ctrl+Cmd+Shift+B via shared Say Window and WindowControls.
The AX owner resolves the current window, bounds child fetches, rejects
foreign-PID nodes, cycles, stale/incomplete results, and caps traversal at
64 nodes / depth 12 / 600 ms between AX calls. Individual native calls
may extend wall-clock time beyond this soft deadline. Editable names and
values are omitted; secure and editable descendants are not traversed.
Secure input suppresses the live request and its result. A generation-tagged
coalesced request avoids replaying a prior window command after a switch.
The lab requires actual fixture traversal in addition to prior AX checks.
Portable tests 13/13, strict portable Clippy passed. Native follow-up not yet
verified. Arbitrary object navigation/activation is still outstanding.


## Window walk and Rust-first direction
Run 47005887778 at f79d7954 fully green: 70 native tests passed, four
ignored; native fixture window walk passed with 13 nodes; 68 foreground
samples, no snapshot failures; speech stop-to-idle 100 ms, not audible.
The founder approved Rust-first architecture and explicit Swift exception
policy. See macos-rust-first.md and OpenSpec tasks section 5. Initial direct
CoreGraphics permission query and Rust CFRunLoop pump implemented, portable
13/13 tests and strict lint passed; native migration validation pending.


## Rust-owned keyboard tap follow-up

Rust now owns event tap, callback, pairing, CF lifetime and teardown.
Portable adapter tests 17/17 and strict lint passed. New unposted CGEvent
native tests and permission-gated listen-only lifecycle gate are included
in CI; neither has been run locally on physical hardware. The secure-input
query and exception-safe AppKit/AX and AVSpeech shims are retained. See
macos-rust-first.md for explicit boundaries and remaining validation.


## Keyboard fixture correction and Rust AppKit identity

CI 47008719041: native lint passed; one synthetic keyboard event test
failed (18/19 adapter tests); release/live gates skipped. beb7efad uses
actual unposted keyboard events and real command modifier semantics.
CI 47058117727 passed native lint and unit-test step; live results pending
at this checkpoint. Rust AppKit identity consolidated in xa11y, with
explicit objc2 exception helper, replacing four Objective-C wrappers.
Portable tests 17/17, target-filtered locked metadata and strict portable
lint passed. AppKit native evidence pending.


## Rust speech pilot checkpoint
CI 47058117727 fully green (76 native unit tests, 4 ignored; 73 AX
snapshots; 13-node window walk; listen-only tap lifecycle; speech stop
116 ms). AppKit test correction e6fe24e6 accounts for an unregistered
CLI process (PID -1); CI 47060178600 native lint/unit tests passed.
Rust AVFAudio pilot implemented behind ALLALOUD_MAC_RUST_SPEECH=1;
default bridge retained and both native smoke gates configured. Portable
17/17 and ARM64 locked dependency resolution passed. Native pilot and
physical acceptance pending. See macos-rust-first.md.
