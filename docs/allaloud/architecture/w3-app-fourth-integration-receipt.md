# W3-APP fourth common integration and targeted receipt — 2026-12-06

D0 fourth common reference 4a326aa67ef4c3ee65fbed9b04ca7060a760d330; binding issue #6 comment 7463606499. Clean merge 840d2312c8b7bceb4810a44008676894579cfa04 reconciles the updated W3-TEXT harness and clipboard fixture without changing common Rust source or lock. This is isolated compatible development, not production activation.

## Exact completed third-reference targeted run

Run 47686916202, attempt 1, at 4f41ee456b60d2ae8f0b621e3062f6dd7961d35d. Both architecture builds, parser and binary seals passed. OpenSpec 47687213073 green. Jobs x64 146200407547, ARM64 146200407194.

| Suite / phase | x64 | ARM64 |
|---|---|---|
| Chess (visible notation) | 11/12 pass, repeat utterance fail | 11/12 pass, repeat utterance fail |
| ChessHidden | 11/12 pass, repeat utterance fail | 11/12 pass, repeat utterance fail |
| ChromeModes input and initial browse return | pass | pass |
| ChromeModes link effect | fail | fail, foreground subsequently displaced |
| ChromeModes checkbox effect | pass | fail at navigation |
| ChromeModes submission effect | pass | fail at navigation |
| EdgeModes input and initial browse return | pass | pass |
| EdgeModes link effect | fail | fail |
| EdgeModes checkbox and submission effect | pass | pass |
| TextReview | all 24 planned IDs pass | all 24 planned IDs pass |

The actual journal and speech/debug artifacts were inspected, not merely job outcomes. Both prior and targeted chess traces show four accepted native callback log entries with notation, two without; exactly one Windows application-notification publication in every case. Both independent move effects passed. Native owner must preserve occurrence identity through publication; W2 owns final causal output, not assumed source of this loss. Keep both exact repeat and same-action dedup oracles.

Chrome ARM64 foreground.jsonl records eligible minimize-known-wsl-prompt at 18:47:04.651 UTC. Reader trace shows WSL foreground at 18:47:01.269, then native edit focus at 18:47:04.704. Ctrl+Home and x/b are passed through with forms=true; speech history shows Cobalt update xq and bxq; no checkbox or button effect was tested in those two phases. Keep historical FAIL statuses intact; separate this prerequisite disruption from the other three actual successful checkbox/submission paths. Link navigation was announced before Enter; actual DOM action unobserved across all four combinations. W3-WEB/native owner still responsible for same-page link activation; no claim of fix.

## Material fixture-only correction

For each independent browser effect require original window handle and PID, foreground recovery only via established known-popup preflight, fresh heading navigation after explicit forms escape, then fresh target speech; unchanged document title during navigation. A displaced window during action/effect observation is blocked (not pass), and the action is not replayed. Do not auto-repair a changed form value or toggle a checkbox merely to pass submission. Keep original action keys, exact expected DOM titles, original browser window, all preceding oracles. Failed phases remain failures unless actually observed foreground displacement prevents attribution; previous receipts unchanged.

38 portable tests passed; diff check clean. Only test/handoff changes relative to fourth common; no runtime source/lock changes. Targeted run on this material harness fix is justified to verify prerequisite handling, not as an attempt to turn unchanged runtime failures green. D0/W5 to review exact native outputs. No actual BlindBase, Office, Mac/Linux or acoustic qualification inferred. No main merge, activation or release.
