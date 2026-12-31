# Streamed Say All and native Linux productivity — implementation checkpoint

Baseline: integration/xa11y-upstream af7ca3f5f007b51621573d681b3367e534efd449,
qualified executable fallback 76f8c68cdcdbac437f5a16a40769de2aeaa44e0e.
No public release, merge to main, invitations, or private-beta distribution.

## Actual prior evidence correction
The earlier 76f8c68 hosted workflow 52878912839 passed seven jobs, but the
Linux x64 job 163702666605 emitted browser_not_on_atspi and continued because
the old browser command had a shell fallback. Linux ARM64 job 163702666805
explicitly skipped Chromium. Therefore the earlier green workflow did not
qualify Linux browser productivity on either architecture. Preserve those
historical receipts without treating them as acceptance of that workflow.

## Implementation
- Say All streams from existing admitted virtual/native sources and owns
  explicit caller-supplied lines without constructing a second whole-document
  queue. No 512-line cutoff; bounded 64-line backward history and replay.
  Progress requires the actual current utterance identity and source epochs.
  Same-document mutation, source loss and protected focus retire stale state.
- Real production speech backends retain bounded content-free live telemetry,
  no raw live speech history; explicit diagnostic modes keep fixture receipts.
- Linux production worker uses scoped foreground X11 window, process
  incarnation and fresh pre-read AT-SPI focus authority. Metadata validation
  runs away from the synchronous keyboard grab with a bounded deadline and
  confirmed release before action. Ordinary input is replayed, no global grab
  or Wayland authorization; explicit owned helper tool UI retains the exact
  document until source invalidation. Native target actions use adapter-owned
  AT-SPI identity and fail closed on uncertainty.
- Linux qualification now requires an actual local WebKitGTK browser fixture,
  native GTK helper input and close/focus, real SSIP notifications, exact
  heading/search/table/privacy outcomes, and an actual X11 owner command in
  isolated Xvfb. Chrome-specific registration remains unqualified rather than
  silently skipped. The existing null-sink PCM fixture is a separate audio
  observation; neither SSIP callbacks nor PCM proves human-audible listening.

## Evidence status
Focused and full portable runtime on the implementation during development
passed (including 600/10,000-line ordered completion, same-document mutation,
Unicode native boundaries, pause/skip, 10 native semantic lab cases, performance
and 25k sustained stress). Exact final source must repeat all gates.
Physical macOS Safari, audible EN/HE/RU, real Windows x64 hardware,
VoiceOver/NVDA/JAWS/Orca coexistence, physical input/IME, and signing are not
closed by hosted tests. Scoped Linux desktop integration is a supervised
candidate only; unqualified Wayland and non-admitted laptop modifier behavior
remain fail-open. No test results are asserted before execution.

## First native browser gate: genuine failure and diagnosis

Workflow 52901192781 (958692f7) completed 5/7: Linux x64 and ARM64
failed actual browser table/heading/password/Find semantic checks, not host
allocation. Windows x64/ARM64, portable macOS/Ubuntu and integrity passed.
Real WebKitGTK registration, native GTK tool UI, SSIP, and other Linux
fixtures had passed their earlier steps. The failing browser was
the owned WebKitGTK fixture, not a substitute for actual Chrome.

The independent source-only probe on Debian 13 x64 used WebKitGTK
2.54.0, GTK3 3.24.49 and AT-SPI 2.56.2, in an isolated Xvfb/D-Bus
session. It observed empty role-name responses and a renderer
disconnect when querying the name of a column-header role.
The numeric-only metadata path traversed the full actual WebKit tree:
heading 83, document-web 95, table 55, column-header 10, table-cell 56,
table-row 90, entry 79, password text 40. The real table had 3 rows,
2 columns, each coordinate (0,0) through (2,1) and span 1.
The ordinary text interface returned the expected English, Hebrew and
Russian fixture lines. Password content getters were never called.
These are actual native source observations, not a claim that application
projection or the full owner/SSIP path is already qualified.

The authoritative numeric enum is AT-SPI2's public
[AtspiRole reference](https://gnome.pages.gitlab.gnome.org/at-spi2-core/libatspi/enum.Role.html)
and atspi-constants.h. Known numeric roles avoid broken role-name
requests; unknown, missing or defunct metadata still fail closed.
Regression fixtures cover the numeric mappings and short-circuit
role-name probes (5/5 local classifier tests). The admitted application
root must prove reachability of a renderer object: WebKit's child
accessibles legitimately use a different D-Bus owner than the UI
application, so D-Bus name equality alone is insufficient.
The next source/owner gates assert exact multilingual Find, four
headings, all six coordinates, table navigation and redaction, rather
than interpreting the root probe or synthetic classifier tests as
application acceptance.

### Production-adapter source proof (Debian x64, isolated Xvfb)

The Rust `linux-lab --audit-browser-source` exercised the actual AT-SPI
adapter with the owned WebKitGTK document and passed: 43 nodes visited,
four expected headings, one 3×2 table, two headers, six cells with exact
one-based positions, table navigation (1,1) Platform → (1,2) Status,
one exact Find occurrence per English/Hebrew/Russian string, one
redacted password, and no canary leak. WebKit's childless native
paragraph Text interface previously lost its text in the Chrome-shaped
projection; Linux leaf projection now preserves it once, without
duplicating parent/child content or overriding legitimate names.
This is source and cursor semantics proof, not yet the full owner,
GTK tool UI, or SSIP integration gate. Hosted testing must still pass.

Exact follow-up local verification: Linux model 99 passing/1 intentionally
ignored; runtime all-features 96 unit, 10 native lab, 1 performance,
1 sustained-stress tests; strict affected Clippy, formatting and
OpenSpec validation pass. Cross-platform exact hosted gates and the
full scoped owner/real SSIP/browser workflow remain required.

Workflow 52905466009 (62726ae3) failed six platform jobs uniformly
at the stricter CI Clippy indexing lint on a new test-only assertion.
Replace the unchecked child index with checked first-child access,
retaining exactly the expected assertion. Local portable + affected
clippy with the exact hosted `-D warnings -D clippy::indexing_slicing
-D clippy::string_slice` flags passes, and Linux model remains 99 passing,
1 intentionally ignored. Local full workspace GTK4 lint cannot build
without system development package graphene-gobject-1.0; the hosted
workspace gate is unchanged. No native runtime change or relaxed test.

## Hosted browser semantics and protected focus incident (b9662874)

Run 52909265189 passed 5/7 complete jobs. Both Linux runners (x64
and ARM64) passed all earlier real native GTK/AT-SPI/PCM and recovery
checks, exact WebKit source/Find/table/privacy/GTK tool/SSIP checks,
and actual 80 live null-sink utterances (80 completed, raw live text
records 0, bounded telemetry 64). The one remaining native step on
both was production keyboard owner admission: the foreground bare
WebKit window had no accessible marked FOCUSED.

An independent owned WebKitGTK/Fluxbox Xvfb probe reproduced this.
Actual Tab navigation produces simultaneous focused scrollpane (49),
document (95), and link (88). Prior BFS returned the first ancestor
rather than the actual deepest target. The corrected bounded
metadata-only traversal resolves a unique deepest branch, rejects
ambiguous sibling focus, unreadable/unknown ancestry, tree bounds,
and stale process identity. Protected focused descendants are
redacted; inaccessible protected containers cannot authorize other
focus. A fresh metadata check precedes both keyboard consumption and
command dispatch. Ordinary input passes through whenever admission
is uncertain; content/speech/consumption fail closed. Confirmed
unfocused childless nodes do not need redundant role/attribute calls.
The fixture uses real Tab/Shift+Tab to navigate actual ordinary link,
nested password, and back, verifies redaction and stale identity
refusal, then invokes Insert+F6 through the real scoped owner.

Local isolated Debian x64 WebKitGTK + Fluxbox + real Speech Dispatcher
0.12 + PulseAudio private null sink: actual focus validation measured
25.144 ms and the full cold Insert+F6 command to populated four-heading
Elements List 1,137 ms; clean owner teardown. This is correctness
evidence, not a claim of production interactive latency. The
bounded scan and safe deadlines may refuse capture for large or
ambiguous trees (no input trapping); further real large-document
responsiveness qualification remains a separate follow-up. Physical
audibility, other browsers and real Wayland are not qualified here.

Final repeat after the conservative protected-container guard passed:
22.179 ms exact metadata validation, 1,153 ms cold command to dialog,
same four headings and protected/stale refusal. Linux native library
13/13, strict portable + affected exact CI lint, formatting and
OpenSpec passed. No production input or audio devices were involved.

### Actual hosted full Linux acceptance (0bc255bf)

Run 52913798270: both Linux native jobs completed all seven stages
(x64 163817283134, ARM64 163817283509), including exact WebKit source,
native GTK tool interaction, real SSIP callbacks, protected/no-canary
checks, 80 completed live null-sink utterances (80 submitted, raw live
text 0, retained telemetry 64), and actual scoped production Insert+F6.
Measured metadata validation x64 22.600 ms / ARM64 27.216 ms; cold
command to dialog 1,128 / 1,162 ms. Receipt artifacts
18309370740 and 18308198455; candidate package artifacts
18309136304 and 18308003844. Ubuntu/macOS portable and integrity passed.
Windows x64/ARM64 both stopped before compilation in the repository-wide
anti-panic source gate because the newly added Linux unit assertion used
unwrap. Replaced that test-only expression with a checked assertion,
preserving behavior and runtime source. Equivalent local first-party
anti-panic scan is zero, native 13/13 and exact affected CI lint pass.
Full exact hosted seven-job acceptance and fresh same-commit package
checksums remain mandatory.
