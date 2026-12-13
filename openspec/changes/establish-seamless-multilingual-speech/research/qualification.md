# Independent qualification and risk register

All ML-01..11 remain NOT RUN for production/native acceptance. Partial research evidence does not change that status. Source revision, executable checksum, OS/architecture, provider/voice version/identity, configuration, fixture hash, trial ID, independent reviewer, raw artifact path and failure disposition required per case. Separate portable, native receipt, acoustic, actual user evidence. Never average away broken language or architecture.

## Proposed measurable thresholds (not measured or approved)

Matched baseline B: same source, provider, architecture, voice, effective speech rate, audio endpoint, workload and build type; multilingual Off vs Automatic for same-language inputs. For switch compare manually prepared consecutive same-rate language samples on same provider and same mixed corpus on VoiceOver (different platform explicitly confounded), JAWS/NVDA on Windows. Record p50/p95/p99 nearest rank and N, cold vs warm separate, bootstrap paired intervals, no timing claims from small N. No monolingual/native audio measurement available here; numbers below conservative engineering proposals, not empirically calibrated. D0 must approve/adjust after actual baselines before implementation acceptance. Existing stricter safety limits always supersede these budgets.

| Measure | Provisional gate and rationale |
|---|---|
| Deterministic supported fixture accuracy | 100% on frozen exact dev goldens where unambiguous, independent holdout >=99% per language and per directed single-word switch (no wrong route concealed); explicit metadata/override cases 100%, unknown false certainty zero. Synthetic baseline 263/263 and 50/50 motivate attempting high exactness, not confidence interval proof. |
| Mapping | 100% original text roundtrip and EGC-valid source boundaries, exact UTF8/scalar/UTF16/opaque revision and direction; zero lost/duplicated words or stale cursor advances in all controls. |
| CPU prep | warm release Rust added p95 <=1ms, p99 <=2ms on <=16KiB source and <=64 spans; cold p95 <=10ms excluding legitimate voice provisioning. Compare same-size monolingual prep overhead, no work in hook. Python experiment ~25us p95 on short inputs gives feasibility only; no extrapolation to max. |
| Audible onset | warm interactive p95 <= matched B+30ms, p99 <= B+50ms, report absolute p50/95/99 and cold start separately; provisional p95 absolute <=200ms, p99 <=350ms subject to calibrated baseline. Monolingual regressions <=10% or 10ms max (larger allowed), no masking via faster voice. |
| Switch gap | p50 excess <=25ms, p95 <=75ms, p99 <=150ms vs matched boundary control; raw gap incl intended pauses reported. Also compare VoiceOver matched case distributions; provisional noninferiority p95 <= VO+50ms, no missed words; review cross-platform confounds. |
| Interruption/recovery | audio stop p95 <=100ms, p99 <=150ms and no stale audio after accepted fence/qualified acoustic window; original stricter native deadlines unchanged, zero old cursor moves or unauthorized resumes; no critical access loss. Independent bypass/escape 100% of failure trials. Recovery next current speech onset within matched existing recovery budget, report p50/95/99, provisional p95 <=500ms only where healthy fallback exists. |
| Resources | no original queue/backing limit increase, no leaked entries or contexts after drain. Provisional classifier package delta <=512KiB, extra warm RSS <=8MiB and CPU <=5% relative to matched ordinary workload, provider context RSS reported separately and proposed <=32MiB additional steady state total; no model download. These are design budgets, not measured. |
| Human quality | >=90% independent task completion per cohort/architecture, no critical recovery failures, >=90% intelligible correctly routed single-word cases per language, blinded paired continuity/naturalness rating median >=4/5 and no >0.5 mean decrement vs VO where comparable, report individual distributions not only means. Adjust with pilot; no claim before consent. |

For each timing cell target >=1000 warm events across at least 5 fresh processes for meaningful p99; >=30 cold launches (p99 descriptive only); balance six switch directions and utterance lengths, report per direction rather than pool hiding failures. Use release optimized builds, identical endpoint/sample rate, fixed seeded order, no private logs. Record monotonic key/semantic request, prepare, submit, native start/mark/end, actual loopback/physical acoustic waveform and user stop timestamp. Align capture and event clocks by calibration marker, report measurement uncertainty/endpoint latency. Annotate first audible phoneme, last audible previous phoneme/first next, and last obsolete audio after interruption; don't infer sound from callback or PCM queued. Calibrate noise floor and intended pauses using same text matched controls; two listeners verify ambiguous phonemes, no trimming meaningful sound. Report gap absolute and excess separately, cold vs warm, volume/rate and failed silent samples. CPU process time per operation, steady/peak RSS after warm and after drain, exact release executable/package sizes and added dependencies, native context counts. Network-off isolated run plus observable traffic absence (authorized lab only), no remote voices, synthetic canary redaction at input/recognition/render/history/diagnostics. No hardware work authorized.

## Independent matrix

| ID | Evidence now | Required independent acceptance |
|---|---|---|
| ML-01 | PARTIAL: 98 synthetic cases, 263 supported spans, 50 internal single words baseline | W2 actual grapheme/script planner, holdout each pair, exact coverage/offsets, no missing text |
| ML-02 | PARTIAL: source metadata gaps and policy examples; no executable production policy | W1/W2 exact/inherited/wrong/missing tags, mixed/unknown provider results, manual and mode negatives, independent goldens |
| ML-03 | PARTIAL: original offset fixture; no runtime editing | W2/W1 scalar/UTF16/grapheme/RTL selection, stale revision, native word/line and read-all anchors, original logical order |
| ML-04 | NOT RUN: documented voices only; persistence prerequisite open | exact provider inventory x64/ARM64, actual selection/rate readback, accessible modes, save bytes, fresh process restart and unchanged bytes; missing/duplicate/remote voice control |
| ML-05 | NOT RUN | acoustic matched onset/gap/marks and intelligibility for every pair, cold/warm, actual VoiceOver comparison |
| ML-06 | NOT RUN multilingual | stop at every boundary, late/wrong/duplicate/cross-case callback, foreign stream, pause/resume, stale plan, device loss, failed native submit/drain, no independent recovery regression |
| ML-07 | PARTIAL: protected fixture excluded by harness only | network disabled, exact offline voices, zero protected values at every stage, bounded load/footprint/CPU and no leaks, overload emergency capacity |
| ML-08 | NOT RUN | Notepad, Edge, Explorer/dialogs, BlindBase, local email/document editing, real native task and independent exit with incumbent |
| ML-09 | NOT RUN | consent-based blind-user HE/EN and HE/EN/RU cohorts, matched reader tasks/audio and independent ratings |
| ML-10 | PARTIAL: contrast cases reveal baseline weaknesses | P1 context/same-script unknown, numbers/dates, punctuation, URLs, abbreviations, names, pronounce vs original marks |
| ML-11 | NOT RUN, deferred P2 | genuine same-speaker local multilingual engine evidence, license/model rights, quality, footprint, device/stop safety; not alpha prerequisite |

Negative controls: invalid surrogate middle, byte inside combining cluster, stale provider range/revision, malicious literal markup, unknown sensitivity, unsupported locale, missing exact voice and remote-only voice, ambiguous selector, profile change during prep, cancel before submit/midspan/between children/after terminal, cross-case reused stream, wrong child ordinal, duplicate receipt, lost completion, over-limit alternating spans and allocation failure, unchanged close/restart, corrupt config interrupted save, audio loss and incumbent recovery. Require original W2 safety/priority reservations, independent emergency behavior, hosted existing parity/strict lint and W1 native gates unchanged. No CI workflow edited by research.

## User protocol

Separate permission, informed consent and accessible instructions; recruit at least 5 Hebrew-English blind and 5 Hebrew-English-Russian blind users for pilot (proposed, not recruited), independent experienced JAWS/NVDA and VoiceOver users where available; include different rates/voices and native Hebrew/Russian speakers. Same supported tasks randomized crossover, personal incumbent remains available and independent exit rehearsed. No real account/email/password or personal data, no coercion or recording without consent. Synthetic browsing heading/link, read/edit line and selection, file/dialog, email-like document, BlindBase navigation, read-all and interruption/recovery. Record task success without sighted help/unplanned reader switch, time/error/help and reason, 1-5 continuity/intelligibility/confidence/naturalness, forced fallback, individual failures and voluntary preference. Capture audio only separate consent, anonymize, no public personal recordings. Stop immediately on inability to recover, don't continue to reach sample size. Qualify offered Windows architectures separately and compare VoiceOver on authorized Mac; no extrapolation.

## Risk register

| Risk | Severity / action / owner |
|---|---|
| No lawful exact Hebrew local voice | Critical; W1 enumerate and render; founder separate provisioning choice, HOLD alpha if unavailable |
| SAPI markup silently picks wrong voice | Critical; exact selector/native proof or reject A, W1/W2 B experiment |
| stale child resumes old speech or shifts cursor | Critical; W2 parent/child identity and original fences, fail closed, W1 native negative controls |
| uncharged native buffers/voice contexts exhaust ledger | Critical; W2 accounting and bounded preparation, no budget expansion |
| protected content exposed or cloud fallback | Critical; redaction before detection, explicit local allowlist, network-off negative; W2/W1 |
| false language guesses same script | High; uncertainty/provenance, holdout/distractors and explicit metadata/override, W2 |
| incorrect grapheme/RTL offset after formatting | Critical; independent native mapping, no source mutation, W2/document/W1 |
| interrupted persistence or stale settings | Critical; prerequisite unchanged, exact native apply and byte save/restart, W2/W1 |
| perceptible pauses despite perfect routing | High; actual acoustic gates; reject provider or architecture, W1/W5 |
| incompatible model/training license | High; no dependencies until exact rights and independent review, D0 |
| proof from one architecture/one user only | High; separate x64/ARM64/cohort qualification, W5 |
| research branch drift from W2/W1 | High; rebase/merge only by D0 after review, exact revisions and no production edits |
