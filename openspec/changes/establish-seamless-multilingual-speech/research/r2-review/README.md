# Final W0-ML research handoff — R2 independent review supplement

2026-12-13. D0 accepted immutable R2 fa733c5614dbcc57f306bd8e21b06f6659b0c0d3 for reproducible research only, and assigned this bounded final supplement in issue #6 [comment 7672696641](https://github.com/AllAloud/allaloud/issues/6#issuecomment-7672696641). No production/native/alpha approval. This supplement corrects interpretation without changing any R1/R2 files, freezes or manifests.

| Finding | Disposition within research assignment |
|---|---|
| R2-D0-01 | Recomputed hypothesis and effective route metrics separately; 18 independently specified synthetic controls and exact run-sequence/offset checks. Production fallback UX and actual audio remain open. |
| R2-D0-02 | Script family is routing evidence only; no general identification or model dependency. Independent unseen human corpus protocol, not a fabricated completed human review. |
| R2-D0-03 | 90 local PCM renders of nine distinct synthetic sentences; no quality, Windows, or offline-isolation claim. |
| R2-D0-04 | Compact fragmentation/source-map design and acceptance invariants for W2; no new prototype/performance campaign or production code. |

Read metrics-and-policy.md, human-holdout.md, w2-contract.md, native-gates.md. Exact results in results.json and expected-runs.jsonl. All 300 isolated cases per candidate passed one untimed full run/order/coordinate check (600 total), and 18 authored negative/control expectations passed; not independently human-reviewed. Stored original R2 distractor predictions were reaggregated, not regenerated. No broad repeat of R2 benchmarks. Python/ICU only, existing installation.

Reproduce in this directory:
```sh
(cd ../r2 && sha256sum -c R2.sha256 && sha256sum -c FREEZE.sha256)
sha256sum -c SHA256SUMS
PYTHONDONTWRITEBYTECODE=1 python3 check_review.py
```
Do not use --record for review: it overwrites the derived evidence only; original R2 remains unchanged.

Completion disposition: W0 research lane parked after this handoff, pending concrete native results or explicit new research assignment. W1-WINDOWS owns founder communication and actual native work; W2 owns compact implementation design; D0 independently accepts exact evidence and interface. Current gate remains actual selected settings save and distinct restart, plus D0/W2 architecture approval and separate native test authorization. No new CI, installation, hardware access, model research, or runtime modifications. Actual native provider selection, speech continuity and interruption are NOT RUN. See final acceptance checklist. No private strategy/content is published.
