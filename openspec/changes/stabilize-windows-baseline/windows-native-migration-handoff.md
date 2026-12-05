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
