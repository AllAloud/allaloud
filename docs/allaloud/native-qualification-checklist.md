# First native reader qualification

This is the practical run sheet for the native slices required by
[converge-xa11y-upstream-foundation](../../openspec/changes/converge-xa11y-upstream-foundation/proposal.md).
It is not authorization to run a reader, a public beta claim, or a new competing test suite.
Reuse the existing native qualification harness and synthetic fixtures. Record outcomes against
the exact integration commit. The current historical evidence does not satisfy these gates.

## Preparation (can be completed before physical testing)

- Build on each native target (Windows x64 and ARM64, macOS Apple Silicon); keep the source
  commit, Cargo.lock hash, compiler/OS/architecture and executable hashes together.
  Hermetic tests, strict Clippy and OpenSpec are required. A linked executable is not an
  approved installer or evidence of real accessibility.
- Review the actual candidate's start and stop entrypoints, session/owner identity,
  profile isolation, permission requirements, hook acquisition, and speech retirement.
  Do not run an inherited remote script or historical executable against the new candidate.
- Provide a tested independent stop path that does not need a responsive reader, provider
  or speech queue. Validate it on a harmless surrogate first. Do not use an unverified PID,
  kill unrelated processes, disable the existing screen reader or enable global auto-start.
- Use a disposable local profile, preserve incumbent settings, and avoid real passwords,
  personal documents, account credentials and raw keystroke logs. No new screen-recording
  permission, elevation, UIAccess, startup service or system keyboard remap.

## First authorized hardware session

Start with one ordinary application, not an entire app matrix. Windows: Notepad; macOS:
TextEdit. Use a local synthetic document with multiple lines, punctuation, combining
characters, a supplementary Unicode character and English/Hebrew/Russian text. No
personal content should appear in qualification logs.

| Sequence | Action | Required observation |
|---|---|---|
| 1 | Confirm independent reader and stop mechanism; launch in the isolated profile | Existing reader remains available; correct owner/profile identity; no persistent change |
| 2 | Move focus between two ordinary controls and the text field | Concise app/title and focus speech; no stale announcement after focus changes |
| 3 | Type synthetic text; move caret by character, word and line; select text | Actual audible output matches the position, including non-BMP/combining boundaries; ordinary keys still work |
| 4 | Interrupt a long utterance, then immediately issue a new command | Audible interruption; only current-session speech resumes; no stale queue replay |
| 5 | Deny or revoke a capability in the controlled fixture; try ordinary navigation | No protected content acquired or spoken; keyboard fails open; explicit bounded recovery |
| 6 | Stop normally, then repeat from a fresh session and use independent emergency stop | Owned processes, hooks/taps, subscriptions and speech retire; ordinary typing and incumbent reader restored |
| 7 | Reopen once with the same isolated settings | New generation, correct local voice/settings, no old lease or stale output |

Stop immediately for unexpected suppression of ordinary keys, unbounded wait, inaccessible
recovery, sensitive-content acquisition, incorrect ownership, a crash, or speech from a retired
session. Do not keep repeating a failed case on the user's daily desktop.

## Receipt and expansion

For each case record PASS / FAIL / NOT RUN; native target, source and artifact hashes,
fixture identifier, outcome, failure detail without content, and whether the speech was
actually heard or only observed in logical output. Separate event latency from audible
onset/interrupt; include denominators, p50/p95/p99, timeouts and CPU/RSS for comparable
workloads. Never substitute replay for native execution.

Only after the first slice and independent stop work, proceed to the already specified
[Windows](../../openspec/changes/qualify-windows-closed-beta/tasks.md) and
[macOS](../../openspec/changes/qualify-macos-closed-beta/tasks.md) closed-beta checks:
Explorer/Finder, browsers, settings, multilingual speech, private-app testing by separate
authorization, packaging and rollback. Keep the same evidence stream, not a separate
acceptance policy. No beta distribution or installation until the independent review.
