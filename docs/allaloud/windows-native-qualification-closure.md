# W0-LAB final evidence closure — 2026-12-04

**Disposition: W0-LAB laboratory acceptance complete; recommend D0 integrate the lab. Product Windows qualification remains incomplete.** The chief review accepted the engineering direction and boundaries. The final native run demonstrates the principal laboratory workflows, including the previously defective Settings and MSAA oracles, and correctly rejects production failures and unmet prerequisites. No demonstrated laboratory defect remains in this run. Do not close the downstream defects, mark canonical/physical product acceptance, merge main, or archive the active OpenSpec change.

## Tested identity and consolidated results

- Tested checkout: 8fd3dbd15a89a9a1d160481710aee445e5fa7582, branch openspec/implement-native-qualification-lab; C0 base cea495c8e0d42f07c09f27cb0b7d9a5c19b53589.
- Exact [run 47231780386](https://github.com/AllAloud/allaloud/actions/runs/47231780386), attempt 1, completed, overall failure. The final handoff commit changes documentation only; it does not purport to be a separate native execution.
- 44 jobs: 35 success, 9 failure (eight native groups plus the consolidated gate). Native build, workspace tests, replay, speech, performance, package and harness groups succeeded. Desktop, browser and framework groups failed. All required job results present.
- 68 suites: 56 PASS, 6 FAIL, 2 BLOCKED, 2 NOT RUN, 2 NOT REACHED. x64: 30/1/1/1/1 respectively; ARM64: 26/5/1/1/1 respectively. 640 PASS assertions, 10 FAIL, 6 BLOCKED, 2 NOT RUN, 36 NOT REACHED, 84 informational rows (not assertions).
- Consolidated artifact [15787089472](https://github.com/AllAloud/allaloud/actions/runs/47231780386/artifacts/15787089472), zip SHA256 3a2744851cc79b3d0864d47e750c6ca797ed864f777245672213c2149e0557a0; coverage.json SHA256 159630b5d98e5a6cb594a9e775458028f3dee62bb9163fb392496960ac0714ce. All 38 expected diagnostic artifacts retrieved; independently validated every manifest, inventory, file hash and attempt binding. Local strict summarize with actual job results reproduced the entire hosted coverage.json structurally exactly. No cross-commit aggregation. The archive inventory in windows-native-qualification-artifacts.json records actual GitHub artifact IDs, SHA256 digests and expirations. Most diagnostic archives expire after 14 days; consolidated report after 30. Preserve authorized copies outside the public source repo before expiry if durable raw evidence is needed.
- Local regression suite 33/33 (including simulated CI variables), strict OpenSpec 29/29, whitespace checks clean. Hosted harness passed. No production source, corpus, launcher implementation, or other worktree changed by closure.

## Demonstrated laboratory workflows

| Suite | x64 | ARM64 | What it demonstrates |
|---|---:|---:|---|
| Settings | 6/6 | 6/6 | Independent UIA transition, matching speech, same final name/control type/class |
| Keyboard | 17/17 | 17/17 | Key pairing and repeat, exact edit/selection, shortcuts, activation, disabled/read-only, reverse Tab, separate direct MSAA/UIA focus, reader feedback without edit mutation |
| Protected | 9/9 | 9/9 | Independent protected local equality and ordinary edit effects; bounded speech/diagnostic redaction; no raw protected trace exported |
| Chess / ChessHidden | 9/9 each | 9/9 each | Single synthetic move; two/one provider notifications; one matching history entry; actual next-pane focus |
| Recovery / Switch / Crash | 11/8/9 | 11/8/9 | Application lifecycle, replacement PID, foreground switching, controlled reader crash and restoration |
| Emergency | 5/5 | 5/5 | External graceful quit and native Tab after process exit. Independent QPC order validated. Stop to fixture focus incl. process launch: 183.7665 / 197.3939 ms |
| ChromeAddress / EdgeAddress | 9/9 each | 9/9 each | Settled, rapid, repeated exact h123 clipboard, UIA edit outside document, return to document |
| Console | 5 PASS + 1 NOT RUN | 5 PASS + 1 NOT RUN | Both exact input lines and distinct independent output records; causal attribution not yet tested |
| Performance / Storm / LargeDocument | 40/8/23 | 40/8/23 | 30 paced, 200-event storm and 5000-node document standard scenarios; no invalid paced latency sample |
| Speech | 5 PASS + 2 BLOCKED | 5 PASS + 2 BLOCKED | OneCore and SAPI voice inventories, COM SAPI PCM file, exact selected SAPI voice and queued purge; no actual audible certification |
| Package | 4/4 | 4/4 | Plain, spaces, safe-start, UNC launcher checks |
| Parity | PASS | PASS | 12,818/13,414 history matches, 392 unchanged accepted divergences, 13,806 observed rows; 12,487/13,480 spoken comparisons; zero new history regressions |

Settings exact evidence: desktop-x64-applications/Settings/{settings-focus-before.json,settings-focus-after.json,settings-focus-confirmed.json,live-results.json}; before Search box, Find a setting (50004/TextBox), after and confirmed runneradmin Local Account (50000/Button), matching reader speech. ARM64 same paths in desktop-arm64-applications: before Settings (50032/ApplicationFrameWindow), after and confirmed Search box, Find a setting (50004/TextBox), matching reader speech. ARM64 contains two matching speech entries during focus-command observation; the test is a focus agreement oracle, not a dedup or causal-origin assertion. The prior fixed-label false failure is corrected. No expansion of accepted labels or weakening of assertions.

Paced focus callback-to-history (not audible) p50/p95/p99/max ms: x64 55/75/87/87; ARM64 59/65/89/89. Command-invocation-to-history (includes launch) x64 72/93/106/106, ARM64 79/87/114/114. 30/30 valid each, zero foreground interference. Separate wall-clock uncertainty remains unmeasured. Do not convert to audible latency or imply percentile SLA from 30 samples.

## Definitive production-defect register for downstream triage

Severity is proposed based on accessibility impact, not a claim of an established root cause. P1 = high / core accessibility or startup loss; P2 = significant reliability/compatibility issue. Assign to the work-package owners listed, not individual people. Historical incidents remain distinct evidence, not additional current failures.

### LAB-P01 — Native ARM64 registration / startup fails (P1, W1-WINDOWS)

Current exact run: 4 suites fail, 8 failed assertions (startup and shutdown of failed process); no interaction with the intended applications reached. All four stderr files say Windows event registration did not become ready within ten seconds. Tauri PE build itself passed.

| Job | Artifact directory | Original startup observation |
|---|---|---|
| 144701436573 | browser-arm64-Edge/Edge | UIA client creation last stage, 0 ms; exit 1, harness elapsed 12,218 ms |
| 144701436732 | browser-arm64-ChromeModes/ChromeModes | UIA focus registration last stage, 7,891 ms; exit 1, harness elapsed 12,212 ms |
| 144701436896 | browser-arm64-EdgeModes/EdgeModes | Harness deadline 15,174 ms, reader still alive at failure snapshot; final debug shows registrations ready at 10,165 ms, then production startup failure and exit 1 |
| 144701436690 | framework-arm64-Tauri/Tauri | UIA focus registration last stage, 7,581 ms; exit 1, harness elapsed 12,143 ms |

Files: reader-startup-failure.json, reader-startup-stderr.txt, reader-debug.txt, live-results.json, native-environment.json, process-architecture.jsonl. SearchHost was foreground at the recorded failure snapshots; this is an environmental correlation, not proof that Windows or the reader alone caused the delay. Earlier run 47225939932 had equivalent startup failures across Performance, Tauri, Notepad, Recovery and EdgeModes; latest successful cases do not erase these. Historical exact paths and IDs are in the preceding handoff.

Reproduce on a disposable interactive native ARM64 desktop: checkout tested SHA, obtain that run's native binaries, verify with tests/windows/native-artifact.ps1 -Machine 43620 -Mode Verify. Invoke tests/windows/live-smoke.ps1 -Suite EdgeModes (or Edge / ChromeModes); for Tauri use framework-smoke.ps1 -Framework Tauri -Machine 43620. Preserve the original deadline, registration-stage timing, exit status and foreground. Diagnose COM/UIA acquisition, timeout and shutdown behavior with W1, including provider stalls and late registrations. Run independently on physical ARM64 as a later gate. No test retry or production deadline change in this assignment.

### LAB-P02 — Distinct equal-text UIA notification lost (P1, W1-WINDOWS with W2-OUTPUT and C1 correlation owner)

Reproduced on BOTH architectures in run 47231780386. Jobs 144701436585 (x64 controls), 144701436611 (ARM64 controls). In desktop-{arch}-controls/Notification/, fixture-events.jsonl has two unique sequence/event IDs and successful calls; reader-debug.txt records two UIA callbacks (chars=26) but only one application-notification dequeue/handled/spoken; speech.jsonl contains one matching utterance; live-results.json fails notification-repeat-announced after the original observation deadline. x64 event timestamps 1796342362271 and 1796342363056 (785 ms apart), first history 1796342362322. ARM64 1796342371713 and 1796342372483 (770 ms apart), first history 1796342371752. Both fixture outcomes True. Same pattern independently reproduced in 47229377000. No causal proof of exact internal drop stage, nor acoustic claim.

Reproduce using verified exact native binary with tests/windows/live-smoke.ps1 -Suite Notification. This fixture performs two separate native button actions and requires one matching announcement per action, unlike the chess test's two provider notifications for one move. Preserve that distinction. Compare separate fixture IDs, callbacks, native event admission, runtime dequeue and speech-history; use C1/C2 typed identity when available. Do not implement broad text dedup, count both callbacks as speech, or weaken the assertion. Both failures intentionally stay red.

### LAB-P03 — Historical OneCore initialization failure (P2, Windows voice owner / W1-WINDOWS)

Prior run 47229377000 ARM64 speech job 144692606833: okur.exe voices --engine onecore returned exit 1, stderr "Initialization failed: OneCore did not start". The old lab aborted before SAPI evidence; corrected independent probes now continue while preserving each result. Exact final run both backend queries and SAPI PCM/queue checks pass; intermittent backend initialization remains a historical reliability defect, not current failure or evidence of inability to synthesize OneCore audio. Reproduce on the same native architecture with tests/windows/speech-smoke.ps1; inspect onecore-voices-stderr.txt and backend-specific results. Do not infer acoustic behavior.

### LAB-P04 — Historical portable launcher readiness failure (P1, W1-WINDOWS / packaging owner)

Prior run 47229377000 job 144692606786, ARM64 package-results.json "Reader and UI did not become ready". The older lab omitted phase IDs; corrected phase-specific result inventory preserves failure and dependent NOT REACHED. Current run package 4/4 both architectures; root cause of the earlier incident unresolved, no recurrent failure in final run. Reproduce with native verified package and tests/windows/package-smoke.ps1 -Architecture arm64 on disposable hosted machine; retain start/stop stdout/stderr and exact phase. Do not classify as physical emergency-stop certification.

### LAB-P05 — Historical initial focus announcement absent (P2, W1-WINDOWS / C1 event-arbitration owner)

Run 47224355369 ARM64 Desktop: fixture-initial-tab timed out despite independent Beta focus journal; actual input effect observed, reader announcement not confirmed. See desktop-arm64-controls/Desktop/{live-results.json,fixture-events.jsonl,speech.jsonl,reader-debug.txt} at that run. Final run both Desktop suites pass 20/20; exact causal mechanism remains unproved. Reproduce with verified native tests/windows/live-smoke.ps1 -Suite Desktop, retain independent focus event and history. Do not mislabel as wrong-foreground refusal.

Native command admission: no new admission defect established by this final run; all four address suites and both keyboard suites pass. C1/C2 ownership tickets, stale-scope and delayed-provider cancellation semantics require later instrumentation, not a claim of universal admission correctness. No production patch attempted for any register item.

## Environment / unavailable capability register

- Firefox x64 job 144701436868 and ARM64 job 144701436754: reader start and Firefox installed pass, guarded fixture DOM edit focus never independently becomes ready. firefox-foreground BLOCKED; four dependent scenarios NOT REACHED; consolidated suite status NOT REACHED. Both reader stops pass. No native input sent into onboarding or unverified document; no Firefox UIA/IA2 compatibility conclusion. W1-WINDOWS/Firefox qualification owner should provide an appropriately provisioned isolated environment and distinct IA2 document capture; do not bypass consent or use Chromium as substitute. No demonstrated defect in the corrected lab guard.
- Speech: both default-audio-endpoint and active-audible-interruption BLOCKED (no default render endpoint). PCM and queue results are not acoustic. Later isolated endpoint/loopback attribution, acoustic microphone and physical listening required.
- Console causal provenance NOT RUN on each architecture pending C1; separate output records and log observations are not proof of origin discrimination.
- Direct MSAA/UIA focus probes passed both architectures. MSAA-only provider path, Java Access Bridge/JVM, Firefox IA2 document navigation, full provider action/identity/events/permissions and C1/C2 native migration coverage remain NOT RUN or unsupported by the current capture path. These are explicit later scope, not lab closure blockers.
- Physical x64, physical ARM64 and virtualized ARM64 Parallels are separate gates. Real BlindBase, incumbent-reader recovery, hung provider/engine disarm, IME/language, 8-hour soak, extended stress, actual acoustic interruption remain unqualified. Follow the physical protocol in the earlier handoff, do not claim hosted CI equals physical evidence. This assignment does not expand into those waves.

## Independent collector closure audit

Downloaded exact final artifacts, regenerated full report; all 38 seals valid, all 68 outcome records structurally identical to hosted output. On disposable copies only, with strict identity pinned and required job results supplied, independently exercised these negative controls:

1. Stale run attempt -> BLOCKED.
2. Duplicate manifest JSON key -> BLOCKED.
3. Changed bytes with unchanged checksum -> BLOCKED.
4. Removed required report with refreshed inventory -> NOT REACHED.
5. Contradictory PASS+FAIL same scenario ID with refreshed inventory -> FAIL.
6. Missing required assertion with refreshed inventory -> FAIL.
7. Forged second notification PASS without second matching history observation, refreshed inventory -> FAIL.
8. Contradictory Settings confirmed focus with refreshed inventory -> FAIL.
9. Mixed executable identities within one architecture -> BLOCKED (actual failures preserved).
10. Forged parity improvement with refreshed inventory -> FAIL.
11. Missing job results -> required gate cannot pass, complete acceptance false.

All 11 negative controls rejected acceptance as expected, original artifact copies restored and temporary directories removed. This supplements 33 permanent unit tests. Manifest seals verify internal consistency and identity, not a malicious actor who can forge every independent artifact and trusted CI metadata. Exact native results retained. The existing collector intentionally keeps the product gate red for missing/failed required suites; do not change it to green solely to close this engineering assignment.

## Integration and rollback

Recommend D0 integrate the lab-only branch after review; use this doc and previous handoff as the evidence basis. Laboratory acceptance is distinct from product readiness. No new laboratory code changes were needed after native qualification at 8fd3dbd1. The closure commit only adds this document, artifact inventory and handoff pointer; no need to manufacture an unrelated native run for a documentation change. Re-execute exact-commit qualification on D0's integrated runtime whenever native inputs or lab code differ.

For rollback, keep C0 parent cea495c8e0d42f07c09f27cb0b7d9a5c19b53589, or revert lab commits in reverse order on the integration branch; no production schema migration or corpus rollback is involved. List commits with git log --oneline cea495c8e0d42f07c09f27cb0b7d9a5c19b53589..openspec/implement-native-qualification-lab. Never reset another worktree or rewrite main. Leave establish-windows-validation-lab OpenSpec active and do not mark later canonical acceptance cases complete. W0-LAB assignment closed; D0 owns integration review and downstream coordination.
