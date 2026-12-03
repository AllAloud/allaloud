# W0-MAC-PILOT implementation and qualification handoff

Scope: native adapter pilot only, starting 4a70c0b02fa0969a60ecd7400e5f43f237bcd51d. D0 architecture cccc7b06 and C0 interface reference 52e9834c reviewed as read-only. The founder's explicit assignment permits targeted native pilot changes; the canonical W0 table says existing evidence/no port edits, so D0 must review this narrow scope extension before integration. No C0/C1 merge, shared engine, Cargo dependency, shared entry point or Windows/Linux change.

## Independent audit and implemented changes
- ReaderSession owns AX/CF on one thread, uses CF equality and local generations. System AX and Workspace identity conflicts reject acquisition; re-query focus/window after attributes. Previously failed snapshots left stale leases and observer initialization was attempted only once per PID. Retire leases on failed sample, check focus owner PID, reject generation overflow, retry failed observer registration with a two-second backoff, check permission and final traversal deadline. Individual 150 ms AX calls do not establish a transaction deadline. Partial notification registration, PID reuse/process incarnation and late label/state semantics still need C3.
- MacEvents owns one worker; on bounded stop timeout it formerly discarded its JoinHandle. Retain it and reject restart until old worker terminates; report panic. This does not forcibly cancel a provider call or guarantee entire-process stop. EventSink is legacy, and admission may lose an already accepted chord after stale focus; C1 reservation and terminal-outcome gate still required.
- Rust CGEvent tap has a bounded dispatch channel (8), no AX or TTS work in callback, exact physical-code chord and fail-open behavior. Poll secure input even without a keyboard event; check AX authorization and observed Input Monitoring revocation outside callback. Tap disables rather than auto-rearming. The preflight result alone is not actual tap readiness. Same-code simultaneous keyboards, left/right modifiers, secure transitions between polls and physical suppression remain unqualified. No additional ordinary-key interception.
- AX text stays opt-in, fixture/TextEdit only, small AXTextArea values (16,384 UTF-16 units), checked selection before full value read, revalidate focus and range after read. Expanded fixture checks exact selected emoji and Hebrew word without logging text. Scalar offsets do not establish grapheme, wrap, caret direction, large-document range or committed edit parity. AX parameterized ranges should be implemented alongside C3/C5 scoped revision and bounded partial text semantics; a local excerpt masquerading as the full TextContext would corrupt shared offsets and continuous reading.
- Native actions: MacActions::focus/activate return false. AomNode does not carry owner-resolved live target identity or authorization; no action based on label, index or native pointer. Added a one-shot explicitly scoped synthetic checkbox AXPress probe guarded by fixture bundle/PID, current focus/window, role, identifier, enabled state, action support and known off state. The scenario requires a later observed on state and independent AppKit action journal; no retry on uncertain receipt. It is not a production action port. Keep runtime action unsupported until C3; no input injection fallback.
- Speech: public AVSpeechSynthesisVoice catalog with exact identifiers/language, validate explicit selection, capture selected ID per utterance and re-resolve at submission on both backends. Missing voice fails rather than silently substituting. Existing queue now captures immutable voice selection and owns a monotonic cancellation generation with a bounded FIFO of at most 64 start marks; default Objective-C backend retained, Rust opt-in. Enumeration uses a small synchronous exception-contained shim because NSArray bindings would require dependency feature changes. Catalog failure leaves only system-default available; no claim about Siri voices or downloaded quality. Existing sync bridge can stall main dispatch; migrate to bounded owner lane after equivalence, no extra scheduler. Marks remain callback-based; stop/interrupt admission immediately retires old queued marks and filters late callbacks by dispatch generation. Duplicate native starts are ignored. Native callback ordering and cancellation passed at 2458aad1; route changes and acoustic verification remain open.
- Packaging: existing ad-hoc ARM64 portable archive now records exact SHA, OS/build, architecture and Mach-O deployment metadata. Native workflow records SDK/toolchain environment. No stable installed app identity, signing/notarization or macOS 14 claim; TCC behavior not qualified. No security-policy changes.
- No new dependencies, copied competitor code, private API, private strategy or cloud speech. Native shims: existing AX/CF exception containment, Carbon public secure-input query, established Objective-C speech bridge plus catalog; keep until Rust coverage and exception containment verified. AppKit identity and tap remain Rust-owned.

## Evidence ledger
Historical pinned run 47060928512: GitHub API confirms SHA 4a70c0b02fa0969a60ecd7400e5f43f237bcd51d, native job 144095927713, conclusion success, ARM64 verification/format/lint/tests/build/package/fixture/tap/both speech steps success. Downloaded historical diagnostic artifact confirms actual fixture, tap and both speech passes, not exit-77 blocks: 67 AX samples, p50 1.570 ms, p95 11.813 ms, p99 111.958 ms, zero snapshot failures. Native callback stop-to-idle 89 ms bridge, 83 ms Rust; acoustic output NOT RUN. No new native PASS inferred. First pilot run 47175605328 at 5c393e97 failed native lint/compile with E0282 (voice catalog Vec type inference); subsequent tests/package were NOT RUN. Explicit Vec<VoiceInfo> annotation fixed the compile issue. Corrected run 47176779195, SHA 2458aad181696e5bbe623c883cf4b5651da0a591, completed success; artifact independently inspected (macOS 15.8.2 build 24H232 ARM64, Xcode 16.4, Rust 1.99.0). AX and Input Monitoring granted. Actual fixture, Unicode selection, bounded window, checkbox AXPress observed state and independent action journal PASS. 98 samples, p50 1.765 ms, p95 30.048 ms, p99/max 106.315 ms, 0 snapshot failures. 192 voice catalog entries including system-default; both explicitly selected com.apple.eloquence.en-GB.Eddy, ordered delegate starts and stop PASS. Bridge first mark 472 ms, stop-to-idle 156 ms; Rust first mark 326 ms, stop-to-idle 108 ms. First-mark time includes enumeration/selection setup; not pure request-to-audio. Acoustic, physical key suppression, VoiceOver NOT RUN. CI records build environment, sample count, p50/p95/p99/max successful snapshot duration, failures and structural outcomes. These are provider acquisition times, not key-to-audio. Use PASS/FAIL/BLOCKED/UNSUPPORTED/NOT RUN per task, OS build, fixture version, SHA, observed state and timing stage. No private text or key logs.
- AC-AA-MAC-AX: f451f592 native regression, wrapped-line oracle, bounded fragment and stale focus leases PASS (47186205262); provider restart remains NOT RUN.
- AC-AA-MAC-OPT: explicit provider opt-in NOT RUN.
- AC-AA-MAC: physical ARM64 CLI, ad-hoc signature and permission diagnosis PASS on macOS 27.0.1 (26A434) for 2458aad1; actual accessibility/input permission denied for the remote launch context. Physical input, acoustics, sleep/wake and VoiceOver coexistence remain BLOCKED/NOT RUN. No grants or desktop settings modified.
- AC-AA-OBJ-04: runtime actions UNSUPPORTED until C3 target identity and effect evidence.
- AC-AA-TXT-01/02: bounded scalar conversion and fixture Unicode selection, not grapheme/visual line/revision routing.
- C0 migration: owner-confined typed identities and process incarnation; map native missing/error to Fact states, selection direction Unknown, bounded query receipts and observed action outcome. Keep native tap until C1 reservation/terminal model; retain actual AX objects only on owner. Do not mark tasks complete from CI alone.

## Application/task matrix (pilot, not product compatibility)
| App | Task | New qualification |
| --- | --- | --- |
| AppKit synthetic fixture | Focus button, checkbox off/on, protected field, bounded window, caret/word/emoji/Hebrew selection | Expanded SHA f451f592 native PASS (47186205262) |
| TextEdit | Synthetic text char/word/logical line/paragraph/selection/delete/read-all/interrupt | NOT RUN physical |
| Finder | Select synthetic files; focus name and role, title; rename via native keys | NOT RUN |
| Terminal | Navigate controls; native typing and output; independent stop | NOT RUN |
| System Settings | Permission navigation and state; no automatic grants | NOT RUN |
| BlindBase | Focus announcements, game list, notation and board; normal shortcuts | NOT RUN |
| Safari/WebKit, Chromium/Electron | Synthetic fixture focus/name/state only; no virtual document cursor | NOT RUN |
| VS Code, Xcode, Word, Excel, Pages, Numbers, Keynote, Preview, Mail, Notes | Focus/menu/dialog/edit task using synthetic content | NOT RUN |
Record actual app version, OS build, task, observed effect, result, limitations; never transfer one app's evidence to another.

## Pilot keyboard compatibility
| Environment | Current behavior / qualification |
| --- | --- |
| Built-in Mac keyboard | Ctrl+Cmd+Shift plus Tab/T/B/Space/Escape and scoped text comma/K/I/P/S/A; physical positions not localized symbols |
| External keyboard | Same CGEvent codes if delivered; simultaneous same-code keyboard pairing NOT RUN |
| Fn/function keys, Insert | No pilot binding; system/app keys pass, Fn behavior and external Insert NOT RUN |
| Caps Lock | Not used as prefix; ordinary system behavior; no final profile |
| Left/right modifiers | Aggregate modifier flags, physical behavior NOT RUN |
| Non-US, dead keys, IME | Printable typing not broadly intercepted; exact chord physical position may differ; NOT RUN |
| VoiceOver, system and app shortcuts | No automatic disable; possible conflicts with exact pilot chord; pass other keys, verify on physical machine |
Later profile owner maps familiar JAWS/NVDA/Mac command IDs, layout behavior and conflicts.

## Physical acceptance and acoustic comparison
Use a test account, a local folder, synthetic fixture and normal reader available. See tests/macos/VALIDATION.md. Record SHA/build info, device, OS, output route, keyboard layout, incumbent reader and app version. Run doctor then permission-gated lab, then explicit reader run; verify Ctrl+C and independent recovery before any extended test. If blocked or silence, stop and revert to prior qualified package. Do not change VoiceOver or system audio settings automatically.
Compare both speech smoke modes using identical installed explicit English voice ID, same rate/volume/pitch and output route. Separate request time, delegate start, audio onset, delegate completion, actual audible completion, stop request and actual silence. CI only observes starts/idle. Use external microphone/recorder with consent (synthetic content only), or separate permitted loopback capture; synchronize timestamps with a recorded reference signal and report clock uncertainty. Repeat at least 20 samples before p95, 100 before p99; report maximum and missed samples. Human listening records quality and interruption, not calibrated milliseconds. Verify pause/resume, rapid replace, stale marks, device change and recovery manually. No actual acoustic results yet.
For coexistence: keep VoiceOver running, confirm regular commands and ordinary typing; test AllAloud only in fixture, silence it and stop, return to VoiceOver; repeat permission denial/revocation and sleep/wake only with safe recovery reader. If conflict or lost access, immediately stop AllAloud and record FAIL. Do not disable VoiceOver automatically. No physical results yet.

## Remaining gates
Stable bundle/TCC/installation, supported OS version, native action identity and safe effects, scoped large text acquisition, wrapping/graphemes/IME, provider restart and exact failure classification, end-to-end key admission, pause/resume and late callbacks, measured CPU/RSS/startup/acoustic output, actual app tasks and coexistence. Preserve existing completed OpenSpec history and leave incomplete items open. D0 reviews branch and migrates contracts at gate; no merge into main.

## Subsequent native-only implementation pass
- 2821021262b625378a441507784f6876fca3ac7e adds bounded parameterized AXStringForRange for small documents, checked CF object/range types, AXLineForIndex/AXRangeForLine through the existing TextContext line field, focused element value/title/selection observer subscriptions and a nonwrapping text epoch. Its run 47179376709 was queued during the subsequent changes; do not infer a pass.
- Follow-up hardens observer retirement on failed notification removal and verifies foreground again after potentially delayed text acquisition. Ambiguous duplicate non-repeat key downs now fail open and retire the old pair rather than swallowing an ordinary key from an unidentified second keyboard. Physical pair uncertainty remains explicit; C1 owns the final multi-device ledger.
- Added native typed text status for permission denial, stale identity, missing/unsupported attributes, protected fields, oversize, malformed ranges and unavailable provider. AXCannotComplete is not proof of a specific timeout. Legacy consumers retain Option, so no shared contract migration. The hard whole-context cap is 16,384 UTF-16 units; large synthetic fixture separately checks a parameterized fragment <=1,024 units without acquiring a full value. This is fixture qualification only, not large-document navigation.
- Added independent AppKit layout oracle for a wrapped line; exact match PASS, demonstrated logical-only/missing native range UNSUPPORTED, missed fixture or incorrect range FAIL. Native snapshot and text acquisition stage timings are now reported separately from the previous composite sample. The fixture tests actual synthetic state, not physical key input.
- Both speech backends expose actual AVSpeechSynthesizer.isPaused status. The new --speech-controls scenario checks a native paused state, queued mark isolation, resume, stop-to-idle and immediate marked replacement; it does not measure audible pause or silence. Default remains Objective-C.
- The archive adds AllAloudPilot.app with provisional fixed bundle identifier org.allaloud.reader.pilot, ad-hoc signature verification, ARM64 check, BUNDLE-IDENTITY.txt and START-PILOT.command. The script runs read-only doctor and requires typing START before foreground activation; Ctrl+C remains independent. The portable console binary remains available. Bundle ID alone does not establish stable TCC grants across ad-hoc builds. Do not install at login or bypass Gatekeeper.
- Full native qualification of the follow-up revision is required before integration/physical use. No new dependencies, shared interface changes, or edits outside assigned native/test/documentation paths.
- Run 47179376709 was superseded while queued. Run 47181540004 attempt 1 had no runner assignment and no executed steps (job cancelled); attempt 2 requested. These are infrastructure blocks, not source or native acceptance failures.
- On physical Apple Silicon macOS 27.0.1 (26A434), the exact 2458aad1 CI archive passed ad-hoc signature verification, Mach-O ARM64 inspection, CLI help and read-only doctor. AX and Input Monitoring were denied for the remote launch context; macos-lab --preflight returned 77 as expected. The native CLI enumerated 181 voice entries including system-default without speaking. No permission grants, hooks, settings changes or foreground fixture launches were attempted. The exact 5cb2ea42 source also passed local native cargo check --locked for all targets/features of okur-macos, okur and xa11y-macos, using the already installed Rust 1.98.1 (not the pinned CI toolchain). Sparse checkout 16 MiB, target 207 MiB, two low-priority jobs, 97 seconds compilation, temporary checkout removed. One unnecessary unsafe warning in xa11y-macos was identified and removed in the next revision. No native behavioral PASS inferred from that compile.
- The final scope fence rechecks permission and exact owner-confined focus/window leases after optional text IPC, including the case where the text acquisition fails but the PID is unchanged. The lab now requires retired focus generations to be rejected and a current generation observed. This reduces stale publication risk, not an atomic provider transaction or C0 identity migration.


## Apache-first feasibility gate (eight capabilities)

This matrix is an engineering readiness assessment, not a claim of daily-use
compatibility. The strongest permission-gated native behavioral artifact
currently available is 0cacd527 (47188618442). The source is not promoted merely
because it builds. No evidence here warrants importing GPL code or changing
the project license; full product feasibility remains open.

| Capability | Implemented / verified | Remaining dependency and acceptance |
| --- | --- | --- |
| Shared Rust runtime with xa11y | Owner-confined AX session, focus adapter and shared engine replay; native CI fixture PASS, physical CLI PASS. No parallel engine. | C0/C3 typed process and target identities, explicit facts, revision/scope receipts; qualify app and provider restart. |
| Native speech with interruption | AVSpeech bridge and opt-in Rust backend; 2458aad1 exact voice selection, ordered starts and native idle PASS. Queue fences and expanded native controls implemented. | Expanded native pause/resume and rapid replacement PASS at f451f592; actual acoustic start/stop, device changes, bounded owner and exit behavior remain open. Retain proven default. |
| Safe keyboard and emergency exit | Allowlisted physical-code tap, bounded admission, clear pairing on secure transitions, permission revocation checks; synthetic pairing and native listen-only lifecycle PASS at 2458aad1. | Real physical suppression/ordinary typing, left/right modifiers, Fn/Insert, multiple devices, secure input, independent Ctrl+C, C1 terminal outcomes. No global injection. |
| Focus and application switching | Focus/window acquisition and stale lease retirement; synthetic control transitions and checkbox observed effect PASS. Native system-wide AX fallback to Workspace required on CI. | Real cross-app/window switches, provider incarnation, labels/states, blocked provider recovery and C3 scope contracts. |
| TextEdit character/word/line | Explicit text opt-in; native fixture caret, word, emoji and RTL selection PASS. Expanded parameterized range and line acquisition implemented, bounded context. | Layout oracle and oversized fragment PASS at f451f592; physical TextEdit editing, graphemes, direction, C3/C5 scoped partial text and committed edits remain open. |
| Finder, Terminal, BlindBase | Shared focus/control announcements exist; no per-app production specialization added. | Physical reproducible synthetic tasks NOT RUN; application-owned keyboard behavior, actual spoken results, no compatibility claim. |
| Browser heading/link navigation | Standalone HTML fixture exists; no macOS virtual document cursor or browser adapter qualification. | Browser-dependent C3/C4 work after native/shared foundations; Safari and Chromium separately. UNSUPPORTED for this pilot. |
| Unresponsive provider/runtime recovery | Per-call AX timeout, bounded window traversal, stale leases, observer retry/retirement, disarmed tap, bounded stop, native speech fault exit. Pure policy and selected CI paths exercised. | Real provider hangs/restarts, process termination under stall, TCC revocation, sleep/wake and VoiceOver coexistence; no whole-transaction deadline guarantee. |

No task in the last column is silently assigned to this pilot if it requires
the shared contract or another agent's exclusive ownership. D0 reviews the
source branch and exact tested SHA before any integration. The experimental
archive is not a general release.

## Native lint and permission-independent regression

- Physical macOS 27.0.1: exact source f451f592c433c978bd86662f39930ff32d560205
  passed strict Clippy on all targets/features of okur-macos, okur and
  xa11y-macos under Rust 1.98.1. The native test run passed 82 tests (7 CLI,
  24 macOS adapter, 51 AX), failed three AX tests due to denied permission,
  and ignored four existing live-provider tests. No full suite PASS claimed.
- The failures were older assumptions that the general xa11y provider could
  always be constructed. The general provider also has an existing
  window-list permission gate; the reader's narrow ReaderSession does not
  use that constructor or request Screen Recording. The revised tests assert
  the existing permission contract; the deterministic unsupported-maximize
  test uses an empty test-only cache and exercises no native target. This
  does not bypass production authorization or count denied live tests as
  functional acceptance. The native fixture and tap retain independent
  permission-gated outcomes.
- Native evidence classifier runs in CI and emits a separate machine-readable
  and Markdown capability ledger. It requires native fixture observation,
  action receipt and journal, stale lease rejection, Unicode and privacy
  checks, and distinguishes unsupported optional range APIs from failure.
  No physical result can be promoted by the classifier. Its deterministic
  Python tests run on aiserver without any native dependency.
- CI also records BSD time wall/CPU seconds and maximum RSS of the packaged
  CLI help process and permission-gated synthetic AX lab. First focus
  observation is timed relative to the probe loop, not process startup.
  These are not live reader overhead, acoustic onset or key-to-audio.
- Avoid extra text IPC for non-AXTextArea focus when the text pilot is enabled;
  this is a scoped optimization, not a measured speedup.
- Subsequent development, builds, lint, automated tests and packaging are
  confined to aiserver and hosted CI. Physical Mac is for acceptance testing
  prebuilt binaries only. Temporary build directories on the Mac removed;
  the verified 2458aad1 test package retained. No system settings changed.


## Expanded native qualification result (2026-12-03)

Run 47186205262 completed successfully on macOS 15.8.2 (24H232), ARM64,
Xcode 16.4, Rust 1.99.0, exact source
f451f592c433c978bd86662f39930ff32d560205. AX and Input Monitoring were
granted. Artifact 15764678948 is the qualified experimental bundle;
diagnostic artifact 15764544162 independently inspected.

- AX fixture: 120 samples, five focus changes, four retired leases rejected,
  five current leases observed, zero snapshot failures. System-wide AX PID
  unavailable in all samples; Workspace fallback matched all 120.
- Snapshot-only p50 0.839 ms, p95 5.607 ms, p99 74.850 ms, max 189.714 ms.
  Composite p50 1.027 ms, p95 9.668 ms, p99 107.379 ms, max 189.814 ms.
- Text acquisition: 59 successful samples, p50 0.860 ms, p95 1.805 ms,
  max 2.200 ms. All 12 rejected acquisitions intentionally Oversize.
  Wrapped visual-line oracle and bounded large-document fragment PASS.
- Both speech backends: 192 catalog entries, explicit selection, ordered
  marks, pause/resume, queued mark isolation and cancellation PASS.
  Objective-C first mark 202 ms, stop-to-idle 79 ms, pause 81 ms,
  resume 119 ms. Rust first mark 231 ms, stop-to-idle 84 ms, pause 81 ms,
  resume 93 ms. First mark includes voice setup; acoustic verification false.
- Listen-only tap lifecycle PASS. Physical input and VoiceOver NOT RUN.
- Follow-up classifier reports all ten synthetic capability rows PASS
  against the actual artifact. Five classifier tests pass on aiserver.
  Follow-up permission-independent tests and resource metrics require new CI.

The qualified build is experimental. Physical acceptance and D0 coordination
remain open; retain the existing default speech backend and do not archive.


## Provider restart follow-up

Added a native CI-only recovery harness for two independently launched,
self-terminating synthetic AppKit instances. A single ReaderSession must
observe the original focused button and window, reject its old leases
after termination, and observe distinct, strictly newer generations in
the replacement instance. Both sides of the transition have separate
bounded observation windows; no external application is terminated or
activated by the reader. Failed snapshots now retire the local observer
source without extra notification-removal IPC to a potentially stalled
provider; same-PID observer retries retain the two-second backoff.
Fixture-only scoped queries also verify the fixture bundle and foreground
before acquisition. Evidence classification requires all three lease
observations and an independent check that the original fixture PID has
exited before the replacement is launched. Native CI qualification pending. This tests a distinct-PID
restart, not PID reuse, forced provider hangs, permission revocation,
or real application recovery. Physical acceptance remains open.


## Follow-up diagnostic and resource qualification

Run 47188618442 passed all native ARM64 CI stages at exact source
0cacd5273e039cf6b5d448d59828d405cbec1955. Package artifact 15767296964;
diagnostic artifact 15768510371. Actual machine-readable evidence reports
all ten synthetic capability rows PASS and physical acceptance NOT RUN.
The new permission-independent unit-test gate passed. Resource measurements
are for the respective processes only (not the live reader):

- CLI help: 20 ms wall time, peak resident set 5,341,184 bytes (5.09 MiB).
- AX fixture probe: 18.10 s wall, 0.10 s user + 0.11 s system CPU
  (about 1.16% average of one CPU), peak RSS 6,619,136 bytes (6.31 MiB).
- First observed focus 85 ms from probe loop start.
- AX snapshots: 123 successes, one failed sample out of 124 iterations;
  p50 1.259 ms, p95 6.211 ms, p99 38.084 ms, max 66.085 ms.
- Text: 61 successful acquisitions, p50 1.142 ms, p95 3.097 ms;
  13 rejected reads recorded separately. No full-reader or acoustic latency
  conclusion inferred.

These are repeatable hosted synthetic measurements, not hardware-user
acceptance. The subsequent provider-restart change requires its own
native CI run.
