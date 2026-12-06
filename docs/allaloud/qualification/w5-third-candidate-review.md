# W5 — third common candidate and native handoff acceptance checkpoint

Date: 2026-12-06. D0 binding directive:
https://github.com/AllAloud/allaloud/issues/6#issuecomment-7462536431
Exact D0 coordination pin 4717916e4ba36aca972a0b1e6cc4dc71473ea366.
Prior receipt 18b1fb65 accepted as evidence only.

## Third common candidate

5979e6d732d5881b7639b7299bd0623e4e9689b9 on
integration/review-developer-preview-3. Exact OpenSpec 47685493148 passed.
Combined CI 47685484847 completed: success. Exact job outcomes in receipt; skipped soak is not a pass. No full native product matrix at this pin.

Independent focused native results on both x64/ARM64, at both d0eee05f
(run 47683230277) and 5979e6d7 (run 47685500261), attempt 1:

| Suite | x64 | ARM64 |
|---|---:|---:|
| TextReview | 24/24 | 24/24 |
| Protected | 9/9 | 9/9 |
| Notepad | 5/5 | 5/5 |
| ChromeModes (original focused cases) | 6/6 | 6/6 |

All four artifacts: 44 sealed diagnostic files each (176 total), exact run,
attempt, compiled and checkout source, independently recomputed source input
fingerprint, native non-emulated process architecture and complete case IDs
checked against exact qualification-plan.json. Independently compared the 19
RichEdit snapshots per artifact (76 total) with expected full native text,
UTF16 ranges, selected text where specified, original fixture PID and event
identity, including deletion, undo/redo, replacement, selection extend/reduce/
reverse, cut/copy/paste and read-only protection. Native caret remains at start
during independent review; speech log indicates review reaches d. Active
endpoint of nonempty selection is deliberately unknown; no IME, audible
output or general C0 receipt acceptance. Binary hashes are recorded manifest
values, not verification of downloaded executable bytes. No complete DP-03 PASS.

## Isolated Windows handoff

ba43e114b434910a9fc250fd5ec1ea7eca2da1bc / 47683504683:
15/15 focused handoff and retained-refetch tests on each architecture; source
and changed-crate strict Clippy gates passed. No Chromium recovery step in
this workflow revision.

89f4a507a12230fd3d75c769f85f21ca592b9151 / 47683522064:
same 15/15 on each architecture, plus actual owned Chromium IA2
5000-paragraph recovery fixture on each. All exact individual names
and job log SHA256 receipts preserved. No uploaded artifacts for these
two runs; native job logs are the evidence.

| Native fixture metric | x64 | ARM64 |
|---|---:|---:|
| Nodes | 10001 | 10001 |
| Original source bytes | 4800045 | 4800045 |
| Windows/pages | 5000/20002 | 5000/20002 |
| Peak observed cache bytes | 1223905 | 1223905 |
| Total fixture duration (s) | 105.979 | 234.233 |

These are whole fixture traversal durations, not first usable navigation,
audible onset or full process allocation. Existing application LargeDocument
failures and host composition remain distinct. Do not merge old historical
platform branches, transfer results to third pin or claim executable acceptance.

## Expanded application effect failures

4f10bb345e5a709b03c4aa0e82f8930f0a72e60c / 47681546648 attempt 1:
50 of 68 suites passed; 12 failed, 2 not-run, 2 not-reached, 2 blocked.
Verified consolidated coverage and eight corresponding native diagnostic
artifact manifests (336 sealed files). Exact harness SHA differs from
compiled SHA 679ed81d8b0b7626f09e50152c39269cf9c25c8b; native build
input fingerprint independently recomputed equal at both source trees.
The workflow's explicit native cache reseal preserves compiled_commit.
Record both SHAs; no cross-revision pass inference.

Both architecture application jobs passed actual Notepad Save As cancel
(original window, bytes and file inventory unchanged), Explorer rename and
console caret edit and ordered 32-emission burst/final prompt. Console
reader causal provenance NOT RUN.

New required failures:
- Chess and ChessHidden, both architectures: original rewind and distinct
  second native move e2e4 proven by independent fixture journal, matching
  legitimate repeated announcement count exactly 0 (expected 1).
  Preserve causal repetition, same-action dedup and both source variants.
  Synthetic chess, not actual BlindBase.
- ChromeModes and EdgeModes, both architectures: Silver link appeared in
  speech log but Enter did not yield independently observed expected DOM
  title. Checkbox and submit effects NOT REACHED. Navigation/announcement
  alone is not activation. Root cause not established by observation.
- Existing Notification and LargeDocument still fail both; Firefox
  foreground remains blocked; actual speech endpoint unavailable.

No transfer from original focused ChromeModes 6/6 to expanded 9-case suite.
These failures stay binding.

## Native executable entrypoint dependency

Source inspection at 5979e6d7 finds run_with_shared_reading only at its
definition in crates/okur-runtime/src/host.rs. No real platform entrypoint
calls it yet. The third common candidate is not an executable vertical-slice
candidate. Exact W2 original_tag_pending with Busy distinct from absence,
W1-HOST withdrawal reconciliation, W3 advisory original demand validation
and platform-only native composition remain owner dependencies. W5 records
this blocker; no implementation, no package assembly or full legacy matrix
on this pin. The next opt-in slice must be qualified on each actual native
architecture at its exact combined revision, with independent original
provider/document/selected speech and terminal evidence; existing DP gates
and founder runbook remain binding.

Reproduce:
python3 docs/allaloud/qualification/verify-w5-third-candidate.py
using retained run metadata, exact Git objects and diagnostic files in
the adjacent W5 evidence directory. Receipt is source/attempt specific,
does not publish raw diagnostic contents, and cannot approve release.

Release decision: HOLD.
