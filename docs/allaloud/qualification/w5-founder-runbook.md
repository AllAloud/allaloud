# W5 founder acceptance and rollback runbook

Engineering-only instructions. Do not begin normal use with a failed
candidate. G0/G1/G2 must be evaluated independently for each platform.
Only a D0-approved exact candidate may enter the controlled founder session.
A physical acceptance session is not a public release.

## Record before each task

Record reader SHA, artifact ID and SHA256, run/attempt, OS build, architecture,
app/provider version, profile revision, locale, voice ID/rate/device, network
status, task ID, synthetic fixture hash, actual outcome, timestamp uncertainty,
positive and negative assertions and recovery. Use disposable synthetic data.
No real password, account, email or private chess data in exported logs.
Record PASS/FAIL/BLOCKED/NOT RUN/UNSUPPORTED/DEFERRED without counting skipped
or blocked results as success. Separate Q0/Q1, Q2, Q3 and Q4 evidence.

## Essential tasks (unchanged DP contract)

| ID | Procedure and independent oracle |
|---|---|
| DP-01 | Cold/warm start, second instance, stop and restart with incumbent available. Verify no hook before readiness, one owner, no lost or stuck key, ordinary typing after stop; deny permission/output and verify no takeover. |
| DP-02 | Tab/Shift-Tab among named button, checkbox, disabled edit, dialog and two windows. Compare actual role/name/state/focus; native shortcuts and ordinary text preserved. |
| DP-03 | In Notepad/TextEdit/GTK editor type synthetic A😀é אב, select forward/backward, delete, undo and save a copy; compare file, caret and selected range. Include IME/preedit and protected sentinel no output/cache/export. |
| DP-04 | Read three marked paragraphs, navigate headings and lines, start continuous reading, stop/resume from verified position. Test long document and document mutation; exact complete supported content or explicit safe refusal, never silent truncation. |
| DP-05 | Interrupt sustained speech, switch app, inject late fixture callback; verify audible cessation and no old speech/cursor progress; separately stall provider and confirm independent emergency recovery. |
| DP-06 | Chrome/Edge/Firefox and Safari where claimed: heading/link/form/table/landmark, actual DOM changes, address bar h123 exact selected text, return to document; test provider/version independently. |
| DP-07 | Keyboard-only settings: voice/rate/volume/profile, save/restart, restore previous values, denied permission and corrupt configuration recovery; no silent fallback. |
| DP-08 | Local installed voice, network disabled, short sentence and continuous output; verify actual intelligible audio, fallback and audible stop. Record backend callback separately. |
| DP-09 | Actual corrected BlindBase: synthetic chess game, game list, forward/backward moves, notation vs explorer panes, board and dialogs, deliberate repeat and stop. Independently record actual board state; separately run incumbent JAWS/NVDA on same task. Synthetic chess fixture is separate. |
| DP-10 | Protected synthetic field and unknown sensitivity; inspect all enabled modalities, history, cache and opt-in exported logs. Verify incumbent can resume independently after stop or crash. |
| DP-11 | Verify approved package bytes, exact architecture/compiled source and internal checksums; extract complete archive, test launcher, settings backup and prior checksummed rollback. |
| DP-12 | Unsupported permissions, oversized lexical/rich units, memory pressure, background event storm, revision change and delayed provider. Safe refusal, bounded worker/queue/memory, no wrong effect, no silent critical loss, independent stop. |
| DP-13 | Braille, extensions and Wayland deferred; do not advertise. Verify safe disabled behavior within required boundary tests. |

Linux additions: test disabled/document/native GUI structural scopes without
invented document semantics, independent review anchor/caret, terminal repeated
legitimate output vs duplicate observations, background redraw and causal
scrolling. Separate compositor permission/discovery, no unapproved Wayland grab.
Keep canonical and additional source variants intact.

## Measurement

Matched machine/voice/rate; use monotonic clocks and record interprocess
uncertainty. Independent native input and focus timestamps, admission, output
submit, synth callback, independent attributable loopback/acoustic onset and
cessation. Report p50/p95/p99/max and missed/duplicate counts for each stage,
including failed samples; never treat API callback as audio. Canonical
safety-performance.md proposed ceilings remain unchanged: 1000 paced actions,
10k events, 10k-node/100-node update, 100 lifecycle cycles, 8h soak, actual
queue high-water, RSS/CPU/handles/native backing drain. Record OS/provider
allocation boundaries and unsupported cases. Do not weaken budgets to pass.

## Safety, recovery, rollback

Windows 11 native folder, matching x64/ARM64 ZIP. Verify entire archive
against recorded hash and retain prior verified extracted package. Keep
incumbent reader available but avoid two active owners. Back up separate
preview settings. Use START-SAFE.cmd first, ordinary installed speech,
no optional external voice provisioning. Learn STOP-ALLALOUD.cmd and
Ctrl+C console stop before arming. If stop fails, use established reader
or Task Manager to terminate known AllAloud process; restart isolated VM
if necessary. Verify ordinary typing and incumbent recovery. Restore prior
settings and package. No elevated permissions or disabled security tools.
Mac and Linux need separately approved native stop/fallback and verified
package instructions before starting. No developer testing on founder Mac.
Terminate trial at any lost access, unintended key/action or secret leak.

## Release decision

All required rows must pass at the exact candidate per claimed platform,
provider and workflow, with G1 safety and G2 actual audio, rollback and
manual acceptance. Independent user daily-use and braille gates separate.
Document unresolved failures and unsupported cases; do not promote solely
on pass percentage or compiler success.
