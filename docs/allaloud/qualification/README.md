# W5 independent Developer Preview acceptance — 2026-12-06

**Disposition: HOLD on all four platform targets.** Exact integrated reader
88d6ac5845cf0896e40bd6e66e2af26e6cb262f8, Windows run 47671617288 attempt 1.
D0 review/approval and founder authorization remain separate. This branch
contains qualification evidence and instructions only, not a competing runtime.

## Inventory and interpretation

- w5-capability-matrix.csv: 129 capabilities × four platforms, 516 rows.
- w5-source-obligation-ledger.csv: 331 original source IDs × four platforms,
  1324 rows. Every source-specific distinction remains required; related fixture
  results are not full case passes.
- w5-supplementary-ledger.csv: 117 supplemental variants × four platforms.
- w5-hosted-scenario-index.csv: all 783 recorded scenario entries, with
  individual outcomes, exact run and attempt.
- w5-evidence-receipt.json: hashes, package manifest/architecture, counts and
  exact provenance. Generate from repository root using the inventory script
  and previously downloaded diagnostics in the adjacent W5 evidence directory.

Status and canonical_outcome are different fields: a scoped native fixture or
portable pass is not a complete canonical acceptance. A blank maturity means
implementation not independently established for that platform; unknown is not
unsupported or pass. Unsupported here means deferred/out of applicable preview
scope, not impossible on an OS. No integrated native workflow or acoustic
qualification claimed from this evidence. Source-register implementation labels
are preliminary, not a per-symbol verification of exact runtime availability.

Accepted additional Linux refinements: documentary reconciliation verified all
129 canonical IDs and union of 331 source IDs, 44 requirements paired one-to-one
with 44 unexecuted scenarios. Private research and raw source registers are
excluded from this repository; private receipt retained in W5 evidence.
Preserve independent review and caret, disabled/document/native GUI structural
scopes, causal terminal repetition and separately authorized compositor
capabilities. No architecture redesign, Wayland activation or automatic
acceptance. Original private archive bytes not available through current file
access; static command inventory count remains unverified against full archive.

## Integrated candidate results

Common CI 47671491316 and OpenSpec 47671500293 succeeded. Native lab:
57 of 68 suites passed, six failed, two not-run, one not-reached, two blocked.
628 PASS, 9 FAIL, 5 BLOCKED, 2 NOT RUN, 52 NOT REACHED, 87 informational.
Both product gates false.

- DOC-P01: both LargeDocument readiness timed out and exit 1 (1/2/21
  pass/fail/not reached each); retained legacy DocumentLoaded budget exhaustion
  (4194121 retained, 416 requested) in diagnostics. No budget increase.
- LAB-P02: second independent equal-text notification absent on both,
  Notification 8/9. Reproduce identical existing suite.
- LAB-P01: ARM64 startup registration watchdog (Firefox run); startup timing
  differs from x64; do not infer provider defect from readiness failure.
- ARM64 EdgeAddress address-repeat differs from h123. x64 and both Chrome
  address suites passed. Actual typing oracle unchanged.
- Firefox x64 foreground blocked and downstream not reached; ARM64 startup
  and stop fail. Provider-specific functionality not qualified.
- Speech 5 pass/2 blocked each; no render endpoint/attributable audio.
- Console causal evidence not run. Actual BlindBase, all extended settings,
  incumbent recovery and physical rollback not complete.

Newer isolated Windows candidate 0db8b47ddfb68eac018dfc60842dbaa7d4d74ada,
CI 47673819062 success, lab 47673821750 failure: 58/68 suites passed,
four failed, two not-run, two not-reached, two blocked. Both notifications
and large documents still failed; Firefox blocked on both; speech blocked
on both. ARM64 EdgeAddress passed in this attempt; not transferred to
88d6ac58 and not closure of intermittent failure. No new candidate integration.

## Platform decision

Windows x64 / ARM64: HOLD. Both have native fixture/packaging evidence, but
required exact integrated behavior and acoustic gates fail or remain blocked.
macOS Apple Silicon: engineering-only. Isolated runs 47588203362 at 67af09f4
and 47589305331 at 6b1ee72a succeeded; native synthetic range and scalar
broker tests do not qualify general AX authority or actual audio/keyboard.
Local 2d0c61ac committed SayAll attachment is reported portable five-case
writer contention evidence, inaccessible as remote exact commit at inspection.
Linux X11: engineering-only. 6a079692 run 47622548798 passed isolated original
connection retirement; d2116891 run 47622828356 failed overall, separate
native pass reported by owner. General foreground/security authority, opaque
allocation, thread stacks, GTK mutation stall and actual end-to-end not
established. Wayland remains separately gated. No unsupported provider claims.

## Measured Windows fixture responsiveness

30 paced alternating native button focus transitions per arch, all matched.
Harness invocation to speech log p50/p95/p99: x64 52/59/60 ms, ARM64 70/74/99
ms. Independent fixture GotFocus to speech log p50/p95/p99: 38/43/45 and
52/55/78 ms. Peak sampled working set 29278208 / 38768640 bytes; sampled
one-core CPU 10.69% / 14.47%; launch-to-hook 311 / 4204 ms. Zero duplicate
matching entries. Clock synchronization uncertainty not measured; these
are not physical key-to-audible or speech interruption measurements.
Memory retention under long-document pressure unqualified.

## Reproduction and gates

Run the existing baseline-build workflow at the exact D0 review branch
only after confirming its head SHA. Preserve its attempt, manifests,
input fingerprints, diagnostics, coverage and failed artifacts. Do not rerun
an already completed red candidate merely to search for a green attempt.
Existing tests/windows/live-smoke.ps1 and qualification plan are authoritative;
LargeDocument, Notification, EdgeAddress, FirefoxProviders suite invocations
must use existing arguments and disposable native runner. Retain independent
fixture effect oracles. No deadline, budget or test relaxation.

Use the [founder task runbook](w5-founder-runbook.md) only with D0-reviewed
candidate and founder approval. Physical/actual manual work is not executed
on aiserver; no founder Mac access. No release, activation or main merge.

## Independent application-effect review and second common candidate

The isolated fixture branch 679ed81d8b0b7626f09e50152c39269cf9c25c8b
(run 47673659891 attempt 1) added two required effect assertions. Reviewed
the exact source delta against 88d6ac58: Notepad saves the original text
plus abc, verified by independent disk read (line endings normalized);
Explorer F2 renames the original file to gamma.txt, verifies old path
absent and bytes preserved. Both independently verify untouched sibling.
Both assertions passed on both Windows architectures. Notepad 6/6,
Explorer 7/7, Settings 6/6 each. Console verified both exact input lines
and two independent equal outputs, but causal reader provenance NOT RUN.
These are actual narrowly scoped app effects, not complete application
acceptance; full lab remains red, including ARM64 EdgeAddress. Do not
transfer fixture-branch results to integrated 88d6ac58.

w5-isolated-app-effects.csv records these 12 observed or unexecuted
assertions. w5-preview-gates.csv preserves all 13 DP rows x four platforms
with exact integrated candidate and conservative outcomes (no full PASS).
Generator reproduces all CSV/JSON receipts from three retained runs and
the pinned normative registers, and cross-checks package executable hashes
against every applicable coverage build manifest.

D0 coordination c0055a7a identifies second isolated common reference
f5276bf28ad80840affb066307a08740cc39c0a4. OpenSpec 47678231448 passed,
CI 47678222935 in progress at inspection; no exact native matrix executed.
This integrates portable W2, test-only host attachment and selected deletion
correction, not complete material native integration. W5 honors D0's explicit
direction not to dispatch another exhaustive legacy matrix before actual
material native integration. No evidence transferred to the second candidate.

## Follow-up acceptance checkpoint: completed second common CI and isolated native evidence

D0's second common pin f5276bf28ad80840affb066307a08740cc39c0a4 now
has eight enabled CI jobs successful (47678222935); ingress soak was
explicitly skipped, not passed. OpenSpec 47678231448 succeeded. The
historical checkpoint above remains intact. No native product matrix
at this pin; the production executable composition is still an owner
dependency. See w5-successor-native-receipt.json, generated by
verify-w5-successor-native.py from retained exact run metadata and artifacts.

Windows eae5297760733a5444ea2d711b590ece11575531: strict CI 47678266382
passed; 47678269869 attempt 1 failed. Both actual Windows architecture
workspace jobs ran eight retained-refetch cases successfully, including
the new shared retirement, native retirement and unvalidated withdrawal
after install. Source review confirms the original transaction writer
barrier is qualification-only, enabled by Windows dev-dependency, with
50 ms bounds, not a production lock API. Do not equate this isolated
writer/fixture result with live application document completion.
56/68 native suites passed; six failed, two not run, two not reached,
two blocked. Both original notification and large-document failures
persist. ARM64 Desktop reader-startup (keyboard hook initialization)
and Advanced native-text-focus/typing-echo failed in this attempt;
Firefox foreground blocked on both. EdgeAddress passed both but is
not integrated closure. Exact failures and test names in receipt.

macOS df2e6f5b83a7e90f4fb64c40fffe46d7d819a6c5: independently downloaded
diagnostics 15963798149 and archive 15963613122 from successful run
47592825654. Verified exact revision in build environment and package
BUILD-INFO, macOS 15.8.2 build 24H232, Rust aarch64-apple-darwin. All
four Mach-O executable members inspected as ARM64; archive member
SHA256s and complete read are recorded. This is integrity/architecture
verification, not code-signing or Gatekeeper acceptance. 18 fixture
status entries PASS; physical keyboard, acoustics, actual app and
VoiceOver NOT RUN. Full synthetic wide-tree traversal verified 10,000,
25,000 and 100,001 children (157/391/1563 pages); total 5.645/21.203/
168.191 s, max page 106/147/275 ms respectively, 160 depth edges.
No revision pin. Native 1.1M UTF16 field 270 pages, 754 ms total,
27.678 ms max fragment, capacity 8192 bytes; direct byte destination
not shared credit. Passive scope/scalar broker and provider restart
fixture evidence recorded. Rust speech callback stop 83 ms, pause 91 ms,
resume 95 ms; these are callbacks, not audible cessation or physical
latency. Do not claim that traversal or speech meets product targets
without comparable exact workloads. No native host composition pass.

Linux: confirmed exact 6a079692 run 47622548798 native shared-credit
job 145996656591 succeeded, including the native test execution step.
Exact d2116891 run 47622828356 native raw lifetime job 146000117874
succeeded (passive lifecycle test execution step), despite overall
Windows gate failure. Raw detailed job log retrieval returned no
content and neither run exposed artifacts; only job/step conclusions
are independently verified here, not per-assertion metrics. No general
foreground, privacy, native allocation or application workflow pass.

The independent follow-up receipt preserves source-specific evidence
without transferring any isolated result to the original integrated
candidate. No additional local heavy build; hosted runs already exist.
Release disposition unchanged: HOLD.
