# W0-LAB native qualification handoff — 2026-12-04

Parent: `cea495c8e0d42f07c09f27cb0b7d9a5c19b53589` (accepted C0); branch `openspec/implement-native-qualification-lab`, dedicated worktree. No production runtime changes, corpus changes or other worktree edits.

## Historical evidence independently retrieved

GitHub run [47094921252](https://github.com/AllAloud/allaloud/actions/runs/47094921252), attempt 1, exact SHA a7ca1dbacd09e5294b8de74c75a565899a1ef866. Downloaded consolidated coverage and all four failing ARM64 diagnostic artifacts via gh run download, not inferred from previous summary. 42 passed, four failed, two blocked suites. Native workspace and compilation jobs succeeded both architectures. Speech file-render probes and synthesis jobs succeeded; both full Speech suites blocked due to no default render endpoint. No acoustic claim.

| Job | Observed independent foreground at refusal | Disposition |
|---|---|---|
| 144215719196 Performance | WindowsTerminal, Terminal, PID 10364, session 2; focus-sample-027 Shift+Tab | Guard refused wrong foreground; no delivered input or performance sample |
| 144215719404 Advanced | WindowsTerminal, Terminal then C:\Windows\system32\wsl.exe, PID 10968; Home and F2 End | Guard refused wrong foreground; remaining native text assertions not certified |
| 144215719510 ChromeLandmarks | WindowsTerminal, Terminal, PID 4652; Ctrl+Home | Snapshot phase incorrectly included reset action; separated phase in new harness |
| 144215719569 Chrome | WindowsTerminal, C:\Windows\system32\wsl.exe, PID 8172 when snapshot failure recorded | IA2 snapshot missing Chrome_RenderWidgetHostHWND; foreground changed by failure time, exact instant of failure unknown |

Every refusal journal points to runner foreground interference. This does not prove why focus changed, that Chrome would have exposed the provider without it, or that the reader would have passed. No reclassification of historical FAIL. Earlier candidate 778ee20b7a1336e0af25ca848ffb65a6614094ff run 47066384355 attempt 2 is distinct (D0 reported 46 passed suites, 2 audio-blocked; 510 passed checks). Do not aggregate with a7. Current C0 replay numbers are unchanged in source; native replay must be freshly executed.

## Implemented incremental laboratory

- `qualification-plan.json`: common immutable expected-check inventory used by live script and independent collector; omitted rows, unknown classifications, duplicate outcomes, malformed JSON, missing evidence and stale attempts cannot be considered passing. Distinct PASS/FAIL/BLOCKED/UNSUPPORTED/NOT RUN/NOT REACHED suite classification. Legacy lower-case statuses retained for compatibility. Informational rows are not assertions.
- `qualification-evidence.ps1`: each hosted diagnostic artifact binds exact checkout SHA, compiled SHA (identical-input reuse explicitly distinguished), run/attempt, PE machine, input fingerprint, compiler, executable and artifact member hashes, native host architecture and OS build/session. Seal only after artifact verification. No use of old-attempt diagnostic artifacts in strict collector; full rerun required for a coherent attempt. Not a cryptographic signature or evidence of semantic correctness.
- `native-environment.ps1`: IsWow64Process2 for running reader, browser foreground process and synthetic PowerShell fixtures, distinct host and emulation machines, matching Default input/thread desktop and nonzero interactive session. Does not imply all subprocesses are native; individual provider/renderer integrity and permission probes still required.
- Chrome/Edge dedicated address-bar suites, both architectures: settled, rapid and repeat Ctrl+L + h123, UIA native edit scope, independently copied actual text exactly h123, return to page with native F6 and verify heading announcement. No network search submission. No claim to have forced delayed provider callbacks or measured native ownership tickets. Links AC-AA-ADDR, AC-AA-KEY-CTX, AC-AA-WEB-01.
- Protected WinForms fixture: ordinary edit before and after, actual password equality verified locally and journaled as Boolean, bounded speech leak check and contiguous canary scan. No raw reader logs uploaded (outside diagnostics even on abort), no protected values, length or value hashes in application journal. Does not prove all diagnostic channels, delayed leakage, IME, synthesis or C1 saturation privacy. Links AC-AA-SPK-06, AC-AA-KEY-03.
- Native page publication readiness replaces fixed initial 3-second wait before browser interactions, phase separates landmark reset from snapshot. Existing guarded injection remains; wrong foreground must never be used. Generic Terminal windows not dismissed just because title is Terminal.
- Performance report adds maximum and explicit clock uncertainty, retaining measured log latency vs actual audible onset distinction. Existing paced/storm/large document scenarios unchanged.

## Provider coverage (scope, not certification)

| Provider | Existing executable path | Remaining qualification |
|---|---|---|
| UIA | WinForms controls, notifications, focus, tree, WebView2 snapshots | Provider-specific action/result, range/selection, identities and permissions; exact C1/C2 integration |
| IA2 | Chromium snapshot and web tasks, browser virtual buffer | Fresh exact-provider evidence, Firefox, document replacement, provider failures |
| MSAA | Lab probe exists; no separate mandatory native suite | Distinct MSAA-only fixture/action/event results |
| Java | No demonstrated native test | BLOCKED until JVM/access bridge fixture provisioned; do not substitute UIA |
| Native controls | WinForms application-state journals, clipboard, focus, existing keyboard pass-through | Independent activation, disabled/read-only cases, layouts/IME, key pairs and native effects |

The same text/name cannot establish cross-provider equivalence. Existing provider fallbacks are not evidence of the provider claimed by a test.

## Physical acceptance and future owner handoff

On x64 hardware, ARM64 hardware and ARM64 Parallels independently: verify exact package SHA and architecture; preserve established screen reader, VM snapshot or independent accessible recovery; run portable safe-start first with no unrelated programs captured. Explicitly arm only after confirming independent STOP-ALLALOUD.cmd accessible via existing reader/host. Verify Notepad and file navigation, real browser address typing h123 without submitting, editable text, application switching, and normal keyboard use after stop and after controlled failure. Exercise synthetic password only. Never disable incumbent automatically. Stop trial for stuck input, uncommanded interception, or loss of speech; use independent stop and rollback. Parallels is virtualized, not physical ARM64 evidence.

Real BlindBase: record known build SHA, fixture PGN and initial board/notation position, reader configuration and provider. Keep incumbent available. Compare actual selected square, resulting move and game/notation state with independently observed app state; run same move with notation hidden/visible, repeated equal announcements at different positions, opening explorer and pane switches. Preserve both extra and missing announcements; no broad string dedup or synthetic fixture substitution. Actual BlindBase package/user check is pending W3-BB coordination.

Audio: existing SAPI selected-voice PCM and queue replacement are file-render evidence, not real acoustic output. Endpoint activity detects system mix, not process-isolated audible output. WASAPI loopback is a candidate independent endpoint measurement; require quiet isolated endpoint, attribution to fixture process and correlation to monotonic trigger and stop, record sample format and buffer uncertainty; no persistent virtual driver installation. Physical microphone/acoustic measurement remains separate. Record voice ID, engine, rate, volume, language and offline state; do not use private speech. Both hosted historical endpoint tests were blocked.

C1/C2 owners: extend these existing fixture IDs with original lifecycle ticket, provider/process/window/document revisions, input reservation and terminal outcomes, actual native completion, stale and protected transition behavior, provenance and bounded requests. Preserve fixture oracle as independent. Exact delayed-callback, queue saturation, native hang, protected transitions, emergency disarm and cross-provider correlation must be separately instrumented; do not infer from portable C0/C1 tests. Existing process exit/restart is not a genuine hung-provider test. No parallel runtime.

Additional unfinished work: real BlindBase and console provenance, Firefox/Java/MSAA fixtures, expanded native control/ARIA cases, native action completion, acoustic instrumentation and provider stall, language/IME, detailed stage QPC instrumentation, extended soak, app-specific real tests, physical gate. Keep OpenSpec active; no completion checkboxes added before evidence. Existing smoke, standard and optional long-duration tiers need separate scheduling with D0. No heavyweight local builds due to disk policy.


## First hosted checkpoint and second implementation increment

Checkpoint 5d4066b2a2fd0146c1f13b3491bac4e590ce029e, run 47224355369: native compilation, workspace tests, replay parity and performance jobs succeeded on x64 and ARM64. The four previously failing ARM64 suites (Advanced, Performance, Chrome and ChromeLandmarks) succeeded as jobs or individual suite reports in this new run. The two protected suites independently recorded nine passing checks each. Chrome/Edge address suites each recorded nine passes on x64; Edge ARM64 likewise. Chrome ARM64 address suite failed before the browser was exercised: reader stderr reports Windows event registration did not become ready within ten seconds. ARM64 Desktop failed at fixture-initial-tab; the independent journal confirms Beta focus was delivered, so it must not be classified as wrong-foreground input refusal. Investigate missing/tardy reader announcement separately. Both speech suites had three passes and two blocked checks (no default endpoint). The harness unit job failed in GitHub environment; explicit strict-mode selection and a simulated CI environment regression test correct the inherited-environment conflict. No claim that this correction resolves all hosted failures.

Second increment: add mandatory Chess and ChessHidden native WinForms synthetic board suites (move e2e4 independently recorded once, separate source notifications, bounded exactly-one matching speech entry, actual next-pane focus), Emergency independent quit plus native keyboard recovery, and replacement PID journal assertion. Console fixture can exercise actual synthetic input and independent equal output; not in mandatory CI until interactive/provenance qualification; explicitly NOT RUN. All new scenarios remain unqualified until their own exact-commit reports. The chess fixture is intentionally not a full chess engine or BlindBase. Emergency tests graceful external stop, not a hung engine. Speech checks are log-level only.

Collector now rejects mixed build identities within an architecture/attempt, validates actual live host/reader/input desktop evidence, and explicitly distinguishes the gate permitting narrowly documented optional blocked probes from complete acceptance. Even a passing gate is not physical or product-wide qualification. Historical unit tests opt out of strict evidence mode; hosted CLI requires it.
