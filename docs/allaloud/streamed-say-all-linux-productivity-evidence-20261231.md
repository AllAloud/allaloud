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
