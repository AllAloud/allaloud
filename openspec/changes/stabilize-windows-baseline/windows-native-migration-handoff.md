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
