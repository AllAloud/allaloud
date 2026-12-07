# W1-WINDOWS native migration checkpoint — 2026-12-06

Status: implementation in progress; active typed interception prohibited. D0 allocated this lane at 5575fab4de65464d0c393ae6d1d2ac6b837b1c58. No shared contract, executable selection, CI workflow or W0-LAB oracle changes.

## Production revisions

- f87891c9cefdb1d75d9293753a36cfa6ac3a8e54 — registration-lifetime callback queues, cancellation, provider teardown and page-owner isolation.
- 1bc360af8b2112e1c7067be36826b528d6fd6018 — explicitly selected passive adapter, separate from legacy configuration; actual native callback owner, no suppression, no text conversion, no synthetic reinjection. Native authority, composition and system-gesture status remain uncertain. This is not qualified physical pairing or secure-input authority.
- 44e8260e4a43d2c129c842b0caff3e2daf9aaf87 — legacy document epoch fences for follow-up page work, changed-part batches and retirement; cancel additional provider work after rejected ingress. This does not establish C1 source identity or independently resolve native document incarnations.

## Verified evidence

- First revision: portable CI 47583683780 succeeded (7 jobs passed, 2 optional soaks skipped); strict OpenSpec 47583686561 succeeded. Native qualification 47583680907 attempt 1 failed overall. Consolidated artifact 15960071920: 68 suites, 55 pass, 7 fail, 2 blocked, 2 not reached, 2 not run. Both complete acceptance gates false. Native compile, workspace tests and recorded parity passed on both architectures.
- Second revision: OpenSpec 47584418944 passed; native run 47584413570 compiled on both architectures; remaining suite evidence and portable CI 47584416265 pending. Legacy executable remains selected for normal lab runs. Native compilation does not establish passive live qualification.
- Third revision: local rustfmt and diff checks passed; laboratory Python suite 33/33 passed before final scope-check edits. Reference separation passed. No heavy local build.
- Exact first-revision provenance and SHA-256 checked for 280 files listed in the manifests of four controls/performance artifacts. Raw evidence remains in hosted artifacts, not this branch.

## Coordination required — D0, W2-OUTPUT and W3-WEB

### LAB-P02, independent notification loss

Both native callbacks appear in each architecture's debug evidence, but only the first is converted and dequeued as an application notification. Existing okur-windows-model/src/event_trace/converter.rs suppresses equal notification text within NOTIFICATION_REPEAT_MS; historical replay test a_notification_is_said_once_while_it_repeats explicitly requires this behavior for historical Settings input. The production fixture raises two independent ActionCompleted notifications (ImportantMostRecent). The current C1 engine can already present independently scoped notifications without synthetic region delta suppression; correct migration requires actual source identity, scope, and callback sequence and W2 final output commitment. Request D0/W2 review for live independently scoped notification path while preserving historical replay and chess multi-provider duplicate assertions. No claim that removing the converter filter alone fixes output.

### LargeDocument, both architectures

In performance artifacts 15960150120 (x64) and 15959408712 (ARM64), page capture completes in 1427/2103 ms respectively, after a focus text read stage of 4830/4478 ms. Immediately after page publication the shared runtime reports event byte budget exhaustion, then RuntimeFault and exit code 1. The 4 MiB per-event budget and total queue budget are shared safety contracts. The exact retained size, depth, and aggregate occupancy at rejection are not yet separately measured. Request D0/W3-WEB review of lossless budgeted large-document ingress (including bounded acquisition and atomic, revision-fenced publication) and focus-text acquisition cost. No budget increase, truncation, admission bypass or test timeout increase in this lane. Latest native scope fences prevent stale/rejected work from continuing; do not resolve the size failure.

### Other open findings

EdgeAddress x64 settled copy differs from h123 (length 15); rapid return to document heading times out on both architectures. ARM64 settled and rapid copies are exact. Repeat tests not reached. ChromeAddress and EdgeLandmarks pass on both in this run; no permanent closure. ARM64 Notepad line times out. Firefox provider readiness is blocked/not reached, console causal probe not run, acoustic speech evidence blocked. LAB-P01 through LAB-P05 remain open and retain original evidence.

## Next dependency/checkpoint

Native owner context acquisition and C1 source lifecycle/registered provider and action dispatch remain outstanding. Coordinate W2 interface before output integration. Preserve legacy rollback and require physical independent qualification before activation. Use hosted x64/ARM64 CI and retain existing tests.

## D0-accepted milestones and new traversal/typed qualification checkpoint

D0 binding decision 0353942d accepts linked native IA2 structural projection
and staged cancellation (6b87bfb7 both native architectures, seven CI jobs)
and read-only browser document focus deferral (21.520ms x64 / 41.162ms ARM64
total focus read, text acquisition skipped). No new standalone repeats.
Legacy LargeDocument still FullFault before publication, independent equal-text
Notification fails, Firefox DOM readiness blocked. Both address suites pass
two consecutive native matrices; intermittent gates remain open.

- e92c93cc isolated typed role/name host fixture: 47600028157 seven CI jobs
  passed; native ARM64 job 145925881525 passes actual provider + shared broker,
  modeled input and synthetic output. x64 145925881583 fails before provider
  button readiness, no command dispatch; 95 other tests passed.
- e7ebe4d6 independent negative receipt retirement on sink fault/close/stop,
  destroy/IA2 role boundaries; no positive C1 grant. 6f8eb30e adds bounded
  button discovery diagnostics, exact expected label/role, no longer rejects
  a whole search merely because a container role is unsupported.
- 18f5140c pins original owned fixture root identity without retaining readiness
  COM object; traversal root acquired only under caller reservation-current
  callback. 328e1975 fixed inline owned frame storage uses same traversal
  implementation; actual page-current checks and deepest-first COM release.
- 542aec9c Firefox setup event-driven DOM focus reporting, bounded F6 and Tab
  in exact original disposable profile/process/window. Original DOM readiness,
  provider probes and h123 assertions unchanged. No claim of passed Firefox.
- 25b3a553 isolated review CI 47601548717 fails test compilation due private
  EventSink::bounded. ad67765f uses actual bounded host startup with no-hook
  sentinel for fault test and standalone public channel for close/stop; also
  records original negative-only notification window/thread/PID creation/session
  and receipt on capture and revalidates on owner. No content added to diagnostics.
  No C1 or W2 authority established; compatibility dedup unchanged.
- fd26b150 isolated review (only typed fixture enabled compared to ad67765f)
  native 47602086890 and strict 47602084526 dispatched, pending at checkpoint.
- W3 proposed shared traversal at 3cb47061; Windows staged integration
  26e8c76c doc-p01-ia2-traversal-fixture.rs reserves original shared cache
  before COM root and tests charged ancestor across accepted root, next real
  page, pending child cancellation, independent old-owner drain. This file
  is formatted source proposal, NOT compiled/native qualified. D0 exact pin
  pending; common sources unchanged. W3 needs accepted-page receipt-bound
  post-admission local continuation commit seam including final page; credit
  consumed on allocate/accept, no new credit or early commit workaround.
  Opaque COM/provider allocation and production revision/protection remain
  unqualified. Coordination issue #3; notification issue #2.


## 2026-12-06 retained native refetch continuation

- Correction A 3ec67ec475a7da33a3d49ce1884df5e6c126ab59: strict CI 47670180088 passed; native 47670183402 both workspace jobs passed all five retained-refetch and three bounded-consumer tests (108 passed, 0 failed, 7 ignored each). Overall native product gate failed.
- Correction B 64645709ab862ba51cf23e62cb36c288d61a38a5: exact owner-lifetime assertions passed all eight named regressions on x64 job 146155442947 and ARM64 job 146155443007 in native 47672749837. Strict CI 47672746622 rejected expect(); corrected without weakening missing-ledger or exact-equality assertions. Windows strict gate/clippy/tests succeeded in 47673042716, but format job failed. Rustfmt correction staged 37c63458; isolated synthetic ref 65b0de7b. Local full cargo fmt --all --check passed.
- Staged native fixture f8633f0639ee47f684e2a8c68c71f32f223ee193 uses the previously accepted actual Chromium IA2 large-document original native first-window reacquisition with WindowsRetainedRefetch. Original native identities, text digest, one acquisition, exact original demand, no replay, retained Busy work, and exact ledger across native owner destruction are checked. Permission and revision remain fixture-scoped; Busy is injected at verifier, not actual independent shared-writer contention. No production authority claim.
- Final isolated compiled-source candidate 0db8b47ddfb68eac018dfc60842dbaa7d4d74ada on review/windows-native-retained-refetch, local formatting passed. Strict CI 47673819062 and native 47673821750 pending at checkpoint; no claim of native success for this exact candidate. Previous matrix failures retained.
- Native 47670183402 continues to fail LargeDocument and independent equal-text notifications; Firefox foreground/DOM readiness blocked. D0 661636a1 independently records HOLD, legacy large-document budget exhaustion, intermittent ARM64 EdgeAddress and Firefox startup failures, and physical/acoustic/coexistence gates outstanding. W1-HOST d0cb332b remains unaccepted. No production/shared-host change, no budget or oracle change, no release.
- Coordination: https://github.com/AllAloud/allaloud/issues/3#issuecomment-7460896159 and https://github.com/AllAloud/allaloud/issues/2#issuecomment-7460896413. Exact common pin and qualification-only shared-writer seam require D0 review. Actual committed host attachment remains W1-HOST-owned. No further standalone repeats merely to obtain a green overall product gate.

## 2026-12-06 host ownership and serial continuation

- eae5297760733a5444ea2d711b590ece11575531: strict CI 47678266382 passed all seven enabled jobs; native 47678269869 passed both workspace jobs (112 passed, zero failed, ten ignored each), including all eight retained-refetch cases and actual owned Chromium 5000-paragraph recovery. The overall product matrix remained red; no activation.
- 324045ecad62fb04d0e0c260d1df174c5bc9259b, isolated compiled candidate bc0e4207fd45a411639f33c328b69a0173df4e72: targeted native CI 47681908090 passed x64 and ARM64, each 14 tests, zero failed/ignored, including the original host ownership handoff, replacement, retirement and abandonment. Stage commit ad10099c. This qualifies the handoff boundary, not executable integration.
- D0 common reference f5276bf28ad80840affb066307a08740cc39c0a4: platform-selected integration f78f6074, candidate be5d4e8bf5589ad99cdac921d1b250217dbc4424, targeted native run 47682399794 passed both architectures; strict run 47682399912 pending at this checkpoint. Existing common writer fixture is reused. No historical branch merge.
- 39c4c040ad67fd99f68c7d3475218e9c743b653e: serial-turn handoff retains exact request, original reservation, rendered work and pending installation without a self-reference or extra scheduler. Corrects loss of a claimed demand when independent verification becomes busy after reservation. Added exact cache and single-acquisition assertions through separate turns, withdrawal, post-install validation and replacement. Isolated compiled ba43e114b434910a9fc250fd5ec1ea7eca2da1bc, targeted run 47683504683; common compiled 89f4a507a12230fd3d75c769f85f21ca592b9151, targeted run 47683522064. Both pending at this checkpoint; format and diff checks passed. No positive native permission or C1 revision inferred.
- W1-HOST now exposes a bounded nonblocking opt-in owner route at 776b2405; actual Windows executable attachment, original provider authority and native speech commitment still require coordinated integration and acceptance. Legacy LargeDocument, independent notification, Firefox and intermittent desktop gates remain open. The attempted isolated notification provider edit was rejected by server command policy and not applied. No bypass of server policy, no release, no main merge. See issue #3 for coordination.

## 2026-12-06 fourth common reference and actual executable

- The prior isolated and common serial-turn native runs 47683504683 and 47683522064 passed. Fourth common reference 4a326aa67ef4c3ee65fbed9b04ca7060a760d330 combined run 47692731057 and native text run 47692748195 passed. Platform delta 9d41c883 transplants only Windows sources and the preexisting qualification seam. No old shared host/core merge.
- Third-reference actual executable 8b5e37a2186d017f5afeb2f71a0bee44ef789fb0 run 47689297891: both builds passed, both execution jobs failed at original SAPI health (0x8004503A) before host attachment.
- Fourth-reference controlled PCM route 9011d49a78eafc44319605fa415d92f0e343c8be run 47695091406: both builds and source/architecture gates passed, both execution jobs failed. x64 146226141122 and ARM64 146226141481 independently report no default render endpoint (0x80070490), original GetOutputStream 0x8004503A, then route probe deadline started=false ended=false. Explicit selected token and file-stream binding passed. The physical endpoint absence and event subscription failure are separate. No W2 start, terminal, or acoustic success inferred.
- cf80cb02bd21153e67af64a746b55a7ae5766544 registers actual SetNotifyWin32Event before SetInterest and checks its borrowed handle. Probe waits for native notification while preserving exact event order, actual completion and PCM requirements and original deadline. Additional timeout diagnostic reports native status and stream extent without speech text. Format and diff checks passed. Actual executable run 47695995520 pending on both architectures. No claim of success until exact run receipt.
- Controlled route is explicit fixture-only, not physical endpoint fallback or production speech selection. W2 native backing remains charged until exact terminal and drain. Host anchor publication retains the exact tag on Busy. Actual executable stop/retirement and independent physical/acoustic/coexistence gates remain unqualified.
- Notification diagnostics 4145de465160af68d38da88151e3d0713520260e on review/windows-notification-diagnostics-4 expose the existing compatibility predicate and actual native receipt ordinal without text or a fabricated causal identity. Historical Settings parity and same-action chess coalescing unchanged. Targeted native verification still required. Coordinate W3-APP/W2 with this narrow delta. Earlier custom provider fixture edit remains unapplied due to server command-policy refusal on the exact Python edit. Operator must explicitly approve that reviewed source-edit operation using an authorized mechanism. A separate issue-comment submission also failed command-policy validation and was not posted. No policy circumvention.
- Local offline Windows GNU check could not retrieve adler2 v2.0.1 from the cleaned shared cache. Hosted native qualification used instead. All work on aiserver and hosted Windows runners. No production selection, merge to main, activation or release. Keep original acceptance tasks open.

## 2026-12-07 fifth and sixth common reference / real endpoint qualification

- Fifth common ce3c240e verified. Explicit PCM route cf80cb02 run 47695995520 and f22616a8 run 47701014309 failed on both architectures despite valid native stream completion, 136536 bytes PCM and subscribed GetInfo masks 0x240000006. No native START/END events or signal. Microsoft documents file-stream output without ordinary audio events. No PCM completion substituted for W2 event lifecycle.
- Sixth common 1c65c13a81dd530ca816d6e35138496d31877893 passed 47704822784 and 47704832940. Windows platform-only transplant 6ce4d288 and notification diagnostics 78556c6c. No historical shared-host/core merge. W2 edd23a17 accepted by D0. Current owned Chromium rich fixture is not an original W3 plain builder and is not passed to the plain API.
- 4f0c180e8d29ef5cad45b519615c51a4e7cf637e adds explicit native render endpoint qualification with original ISpAudio object identity, selected SAPI output token, independent Core Audio default endpoint ID/state and actual stream events. No route fallback or claim of physical endpoint/token mapping. Both 47709994496 builds passed and executable failed at endpoint prerequisite.
- 122d6cce28721e26c2087c95978d4ec59881e591 independently enumerates active render endpoints before selection. Run 47710315211 jobs 146274233134 x64 and 146274232932 ARM64 both found zero active render endpoints. Default endpoint 0x80070490 and original GetOutputStream 0x8004503A. Neither a default nor an alternate active endpoint is available.
- d53c902e9fc28b5b4ce0e970e0a94a063f192ff2 fixes premature native_drained when a host tag is absent but native work/backing remains. Separate actual active-stream interruption qualification requires original START, native speaking state and unsignaled completion handle, native purge/end evidence and exact zero backing/ledger drain. No deadline increase. Run 47710700082 both builds and source/architecture gates passed. Both executions failed at the independently unavailable endpoint, so actual interruption was skipped.
- cc8e753e7de6e6cc4ba6155016a01c9624a554b8 retains exact health ticket and observed evidence on report Busy. No fresh ticket, repeated probe or extra speech. Formatting/diff checks passed. Exact native run 47711067192 still building at this checkpoint. Review branch review/windows-preview-common-6. No further hosted endpoint repeats merely to obtain green.
- Independent original notification artifact 47701172947: x64 Chess 4 receipts / 1 publication / 3 suppressions, ChessHidden 2/1/1, Notification 2/1/1. ARM64 same chess counts, notification setup incomplete. Every captured receipt had empty activity ID and stale original observation ticket, despite known sender and current foreground. This establishes compatibility suppression, not causal equivalence or positive C1 authority. Keep historical and independent-action oracles. The earlier custom private provider fixture edit was refused by command policy and remains unapplied. Explicit operator authorization for the exact reviewed source edit via approved script_run is required. Even explicit fixture correlation cannot establish stock provider causality.
- Remaining independent qualification needs authorized non-founder interactive Windows x64 and ARM64 hosts with supported active render endpoints and installed SAPI voice, actual native START/END/stop, independent acoustic witness, physical input/coexistence/rollback, original provider correlation and outstanding Firefox/legacy matrix gates. No production activation, main merge, budget or oracle changes. All work on aiserver and hosted runners.
- D0 coordination: https://github.com/AllAloud/allaloud/issues/3#issuecomment-7466318769 and https://github.com/AllAloud/allaloud/issues/2#issuecomment-7466322114.

## 2026-12-07 seventh reference and operator qualification

- D0 exact common a34fd2441fc5a73a44f71d170b23627bd1deba3d: combined 47712948983, OpenSpec47712956862, native text47712963643 and browser47712971675 all PASS.
- Seventh Windows isolated candidate 46f4c38e926a189f1890b266b0404c1297cdcae5 (review/windows-preview-common-7). Platform transplant 8a5d63b3 preserved accepted clipboard observation and both native consumer modules at the one declaration conflict; exact common core, host, Cargo.lock, clipboard observer and baseline workflow unchanged. Formatting/diff PASS. Hosted 47714396035 is build/source gates only, never an endpoint retry or native execution pass.
- Interactive runbook and evidence collector cc556c5b, included in candidate. SHA256 0883af3660ebd59791054d53f62db4f5e470d2a5099e4cb7443e3ab1214eb363. Explicit operator-selected source/architecture, clean checkout, existing native toolchain and active render endpoint, locked build, separate native completion/active stop and independent acoustic evidence. No machine provision, system device installation, default changes or founder Mac use. Script not executed on Windows.
- Prior cc8e753e exact native47711067192 failed both architectures before attachment, active devices zero. Native interruption and physical/acoustic gates remain unqualified.
- Review-only private provider source proposal 7088e1d200ffca481b9a76f68ea4b6bca9e85699, script SHA256 ad2ccab78f45ce11025d0a6231c29527746cf449634e81a14f8c3a2d64909c9a. Earlier rejected exact command bytes not recoverable; this is newly authored review-only source, not a retry. AST syntax and all 26 exact source-replacement preconditions verified read-only. No script execution or source edits from it. Explicit operator authorization required for exact reviewed one-off via approved mechanism as debian on clean 46f4c38e. No general stock provider causal grant. Stock empty activity/stale original ticket prevents positive same-action relation. Independent oracle failure retained.
- W3-APP notified of seventh independent_oracles.py first chess move total-count assertion (1) conflicting with expanded two-action journal. Requested precise independent first/second move/source assertions, not weakened tests. W2 5694c9fd portable delayed backing review and e0ccc409 native prerequisite documentation noted; no unaccepted shared successor merge.
- Coordination https://github.com/AllAloud/allaloud/issues/3#issuecomment-7466807147 and https://github.com/AllAloud/allaloud/issues/2#issuecomment-7466810773. Maintain 5 GiB disk floor, no further hosted native audio retries, no production activation/main merge/release.

## 2026-12-07 eighth common and sealed native test artifacts

- D0 eighth f1d3f8ab2f951f9946c865421710dacf3b6d6976 combined 47776248007 eight enabled PASS, OpenSpec47776257822 PASS, native text47776267528 both PASS. Seventh Windows 46f4c38e run47714396035 both build/source gates PASS only; no artifact retained and no actual native acceptance.
- D0 founder authorization permits only coordinated TESTING in Windows 11 ARM64 Parallels guest; no development/build/install/default change/elevation, concurrent agents, incumbent screen reader disablement, unrelated data or unscheduled interception. D0 must first verify guest readiness, active supported endpoint and SAPI, Chromium/runtime, independent emergency stop and approve exact artifact/test slot. No founder access/transfer initiated. Native x64 independently required.
- Eighth platform-only cd29b0ff096bcdd24ea2b7cf6a87320d52175d01 parent f1d3f8ab, normal repo API in memory on aiserver while local disk below floor (no local write or new checkout); after space recovery fmt/diff PASS. Disjoint accepted seventh/eighth delta, exact shared host/core/lock/baseline unchanged. Health-loss emergency cut and retained original native owner, no new work. Native execution not qualified.
- Build-only 47779935538 both arch PASS; private artifact16041138812 ARM64 archive sha256 09746af2b9ff1873494104012997dcf3a74d5f7999c299efdc3de2784d1e574e, exe e91ab5c6f9c1f14ebfb9f3f49c2e8d80f20f27c113de1c60d0227c494be9985d (14610944 bytes, AA64); artifact16041294888 x64 archive sha256 8c9036a4d6f051e6df9737ebc5c3950f3f623165f562a6160a145959aff0cb73, exe 6cc4e4aeb83c8c95a1c014ab59c78e025c6bbb164fbb58c5d443202d3496237d (16599552 bytes, 8664). Actual ZIP bytes, exact archive file set, lock/fixture/runner hashes and W2 76036c94 independent PE32+ digest/header verifier PASS. Both artifacts retained as prior build-only evidence, NOT approved for guest execution.
- W2 identified material distinct context-loss return paths in cd29b0ff. Corrected exact candidate 8490956f1f1e320c27df098b3ebcaa6ee257a58c on review/windows-preview-common-8-safe-stop, exact common parent f1d3f8ab. Original context loss, publish error or changed generation now requests same original cooperative retirement, skips health and new work, distinct failure remains failure. Missing pre-purge status/handle witness no longer prevents exact authorized original purge attempt, but cannot qualify actual active interruption. Native observation errors log unestablished drain. No deadlines changed. fmt/diff PASS. Hosted private sealed build-only run47781316771 both building at checkpoint; syntax parser checks standalone runner, no endpoint run. Actual context/health-loss stop and native completion/interruption/acoustic remain unqualified.
- Standalone no-build runner hash 2a7127eb792dfc3ab5106f757007124de2c5298dd95380174093500c37502a72. Requires independently approved source, archive/exe/runner hashes, native OS/PowerShell and active endpoint/voice, exact private fixture scratch and case-specific evidence. Actual PE imports recorded including VCRUNTIME140.dll and existing Windows DLLs; no install permitted. Outer guard/forced termination not native stop. W2 independent verifier and runbook complementary; D0/W5 actual evidence and virtual vs physical classification required. No use of prior build-requiring script on guest.
- Notification stock empty activity/stale original receipt remains unsupported for positive causal correlation. 7088e1d2 exact review-only script still NOT authorized/executed; founder testing authorization does not supersede unrelated source policy. W3-APP per-action oracle correction remains its lane. No change to legacy compatibility or independent oracle. W1-HOST fa2b4ef6 startup drain correction source review compatible, pending independent D0 qualification; not merged into native candidate.
- Coordination https://github.com/AllAloud/allaloud/issues/6#issuecomment-7476391183 and prior artifact receipt https://github.com/AllAloud/allaloud/issues/6#issuecomment-7476308365. All development aiserver/hosted CI; no founder use, no main merge, release, production activation, budget/oracle or policy relaxation.
