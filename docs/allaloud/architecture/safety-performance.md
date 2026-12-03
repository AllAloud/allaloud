# Safety, responsiveness and measurement

Safety is a release invariant, not optional functionality. Independent native emergency escape bypasses reducer, provider, speech and extension queues; atomic lease expires if engine stalls, OS hook/tap disabled or removed by owner/supervisor; external stop/kill mechanism available if entire process is wedged. Stop should not require speech. Normal keys pass without waiting for engine; accepted pairs drained when safe, foreign keys never synthesized. On sleep/wake, session switch or permission loss retire epoch, disarm, clear pending work and requalify before user-approved takeover. On startup deny takeover until permissions, events, selected output and supervisor ready. On shutdown disarm first, cancel work, release own synthetic buttons/device, bounded joins, then terminate if stuck. Native thread affinity (COM, Mac run loop) must be honored; no forced thread kill. Logical cancellation before dispatch and stale-result rejection after native call are distinct. If provider hangs, quarantine lane; bounded replacement count, process restart if owner cannot be recovered. A watchdog cannot promise to abort a call. Optional voice/extension failure must not crash core.

## Event causality
Independently acquire focus/selection/property/live events whether input passed or consumed. Reducer classifies active-focus vs background, only active scope changes user-facing context; explicit notifications can be spoken per profile. Correlate by source object identity, event semantic kind, revision, causal token if known, focus epoch and bounded time window. Prefer actual paired event evidence, not text alone. Deliberate repeat, new key intent, changed source/revision or explicit read must survive. Existing a7 short atomic event/focus echo guard is a candidate, not verified cause. Keep diagnostics structural, opt-in synthetic event IDs. BlindBase corrected app test across readers/panes first; upstream repair where app violates OS accessibility or key ownership.

## Initial engineering ceilings (proposed, not measured)
Matched machine, OS/app build, voice/rate and output route; run cold/warm, 1,000 ordinary commands where practical, 10k events, three 30min trials, 8h soak. Record p50/p95/p99/max, missing/duplicate rates, queue count/bytes high-water, provider calls, CPU/RSS, cancellation and audio/tactile. No comparative claim until benchmark. Budgets may tighten after pilot; changes require evidence and safety review, no relaxing to mask regression.

| Metric | p95 target / p99 ceiling | Measurement |
|---|---|---|
| Native key callback | 0.5 / 2 ms (max 5ms under normal load) | hook entry→decision; no provider RPC |
| Key→semantic command | 10 / 25 ms | physical/injected event→admitted reducer command |
| Native event acquisition | 20 / 75 ms | fixture mutation timestamp→envelope; clocks calibrated |
| Focus→announcement submit | 60 / 150 ms | native focus observation→semantic utterance submit |
| Audible onset | 180 / 350 ms | fixture focus/key→actual loopback acoustic onset; voice/rate matched |
| Speech interruption | 80 / 150 ms | key/stop→audible cessation, not idle callback |
| Braille frame | 50 / 100 ms | focus→transport ack; tactile hardware verified separately |
| Initial document | 250 / 800 ms (10k nodes, first usable partial) | root→usable navigation; total build separately |
| Incremental document | 50 / 150 ms (100 changed nodes) | mutation→updated navigable revision |
| Emergency bypass | 100 / 250 ms (max 500ms for next ordinary key) | independent stop→native key pass, even hung reducer/provider/synth |
| Startup readiness | 2 / 5 s cold, installed voice | start→native event/input/healthy output ready; no model download in path |
| Resources | idle CPU <2% one logical core; core+native RSS <200MiB excluding measured optional model | report actual total with models; no growth >10MiB after warmup over 8h absent workload expansion |

Overload: live ingress existing 256 items, initial 4MiB payload bound; 16 outstanding queries/provider; max 2 potentially blocked worker lanes/provider as starting policy, no unbounded spawn_blocking. Document page max 1k nodes or 1MiB, total active cache budget 32MiB initial; signal partial, never silently truncate. Output queue initial 32 utterances or 256KiB, control independent; Braille latest-frame queue per device. Diagnostic ring 4MiB opt-in, no private keys/text. Validate budgets with high-water and allocation profiling; adjust by workload evidence. Mandatory gates: zero wrong-target actions, lost ordinary keys, protected-content leaks, unrecoverable keyboard loss, stale foreground output and silent critical overflow in supported fixtures. Report deliberate shed counts and resync events separately from lost critical events.

Measure incumbent readers lawfully as observed behavior on same hardware, app version, task, synth/rate where possible; otherwise report mismatch. Keep recorded speech agreement, automated model correctness, native integration, acoustic/tactile and independent blind-user usability separate. Native harness injection overhead is not key-to-audio; record physical/loopback data with consent and synthetic fixtures. No background uploads.
