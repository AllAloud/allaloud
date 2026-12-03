# Acceptance and implementation gate

Normative catalog: docs/allaloud/architecture/acceptance-catalog.csv and supplementary-acceptance.csv; source-crosswalk.csv retains source-specific native and shared obligations. All cases NOT RUN unless actual evidence is attached in implementation branch. Unsupported does not satisfy an advertised capability. Use qualification-protocol.md and contract-implementation.md.

## Dependencies and ownership

- W0-LAB: evidence infrastructure; prerequisites W0-INTEGRATION; owner Lab owner; exclusive scope tests/windows; okur-lab; Windows CI workflows, no runtime edits; gate G0 reproducible evidence; actual native tests as capabilities land.

## Capability cases

### AC-AA-VAL-01 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Evidence/CI verification.
- Given: Pinned inherited replay corpus and accepted-divergence registry.
- When: Run exact baseline and candidate with same denominators and scenarios.
- Then: No unexplained regression or removed test; speech-history and synth-input metrics distinct.

### AC-AA-VAL-02 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Evidence/CI verification.
- Given: Synthetic audible onset marker and physical Braille test if claimed.
- When: Measure actual output against native callback and submit timestamps.
- Then: Distinct measured stages, hardware/route recorded; callback-only or viewer-only cannot pass physical gate.

### AC-AA-PER-01 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 + Q2 + Q3 actual output or physical measurement where applicable.
- Given: Reference hardware, matched app/voice, 1000 paced actions.
- When: Collect timestamps, queue depth and actual audio for cold/warm.
- Then: p50/p95/p99/max and misses published, meet approved stage budgets, no invalid sample hiding.

### AC-AA-PER-02 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 + Q2 + Q3 actual output or physical measurement where applicable.
- Given: 10k node fixture, 100 changed nodes and 10k event storm.
- When: Load, update, measure partial/complete and queue pressure.
- Then: Bounded memory/workers, first usable and incremental timings recorded, no silent critical loss.

### AC-AA-PER-03 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Q1 + Q2 + Q3 actual output or physical measurement where applicable.
- Given: 8h soak plus fault injection and repeated lifecycle.
- When: Hang provider/speech/reducer, recover, run workloads.
- Then: No unrecoverable keyboard loss, bounded resource growth, recovery latency and failures explicit.

### AC-AA-GOV-01 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Evidence/CI verification.
- Given: Dependency manifest and independently authored fixture provenance.
- When: Review actual lockfile/licenses and evidence sources before integration.
- Then: Apache-2.0 retained, notices preserved, no incompatible source import/private fixtures published.

### AC-AA-GOV-02 — P0
**Scope/evidence:** Windows x64/ARM64; macOS; Linux capability-gated; Evidence/CI verification.
- Given: Task matrix with native pass, replay-only, failed, blocked and unsupported examples.
- When: Generate release evidence and scope report.
- Then: Only verified supported task claims; all limitations and denominators visible, no green by omission.

### AC-AA-ARCH — P0
**Scope/evidence:** Windows x64 and ARM64; equivalent other OS paths separately qualified; Evidence/CI verification.
- Given: Two native Windows packages with manifests, hashes and PE header.
- When: Verify exact build/compiled SHA, architecture and artifact attempt selection.
- Then: Matching x64/ARM64 artifacts, checksum and exact source correct, stale attempt rejected.


## Source obligations

The following source-specific distinctions must be addressed for their mapped cases, not silently dropped. A deferred native expansion is not promoted by passing its shared baseline case. For supplementary IDs run the explicit C-NV variant in supplementary-acceptance.csv.

- TO-EXT-05 → AC-AA-GOV-01: Deferred source-specific expansion; Reviewed synthetic integration reproducible before distribution
- TO-VAL-01 → AC-AA-PER-01: Qualification required; 1000 synthetic transitions plus physical audio and supported braille measure; report p50/p95/p99, misses, app effect and stale results
- TO-VAL-02 → AC-AA-PER-02, AC-AA-PER-03: Qualification required; Large tree and event storm preserve newest focus and stop
- TO-VAL-03 → AC-AA-VAL-01: Qualification required; Compile, replay, fixture, live physical outcomes separately recorded
- TO-VAL-05 → AC-AA-GOV-01: Qualification required; Reject private API and incompatible dependency; build both target arches
- VAL-01 → AC-AA-VAL-01: Qualification required; Independent fixtures, parity integrity and separate native effect. Record exact SHA/OS/provider, native action, output, privacy and recovery; no promotion from replay.
- VAL-02 → AC-AA-VAL-02: Qualification required; Measure audible and physical cell/visual outcome separately. Record exact SHA/OS/provider, native action, output, privacy and recovery; no promotion from replay.
- PER-01 → AC-AA-PER-01: Qualification required; Stage timestamps, tails and bounded work; do not hide misses. Cold/warm p50/p95/p99, event loss, queue high water, RSS/CPU and soak.
- PER-02 → AC-AA-PER-02: Qualification required; Large document partial state, repeated load/cancel and long soak. Cold/warm p50/p95/p99, event loss, queue high water, RSS/CPU and soak.
- PER-03 → AC-AA-PER-03: Qualification required; App/version task outcomes and critical loss-of-access reporting. Cold/warm p50/p95/p99, event loss, queue high water, RSS/CPU and soak.
- GOV-01 → AC-AA-GOV-01: Qualification required; Preserve Apache/NOTICE; independent license/provenance review. Audit provenance and license, track requirements and exclusions, independent acceptance.
- GOV-02 → AC-AA-GOV-02: Qualification required; Evidence-based classifications and explicit deferred gaps. Audit provenance and license, track requirements and exclusions, independent acceptance.
- NV-MATH-03 → AC-AA-GOV-01: Deferred supplementary expansion; active safety/negative tests remain required; Additional optional math authoring/conversion/provider selection; separate future decision.
- NV-SEC-03 → AC-AA-PER-01: Qualification required; Bounded provider/plugin failure and cancellation.
- NV-EXT-05 → AC-AA-GOV-01: Qualification required; Independent contribution, compatibility metadata and review.
- NV-VAL-01 → AC-AA-PER-01, AC-AA-VAL-02: Qualification required; Actual effect and audible/tactile onset, cold/warm.
- NV-VAL-02 → AC-AA-PER-02: Qualification required; Scalability and storms with partial data.
- NV-VAL-03 → AC-AA-VAL-01, AC-AA-VAL-02: Qualification required; Layered independent evidence and no promotion from simulation.
- NV-VAL-04 → AC-AA-PER-03: Qualification required; Task coverage by app/version/provider/locale/output.
- NV-VAL-05 → AC-AA-GOV-01, AC-AA-GOV-02: Qualification required; Public API and dependency provenance.
- NV-VAL-21 → AC-AA-VAL-01: Qualification required; Windows native x64/ARM64 architecture matrix, installed/portable.
- NV-VAL-22 → AC-AA-PER-02: Qualification required; Stress repeated app/voice/device/extension cycles and sleep/wake.

## Acceptance and rollback

Attach exact SHA, provider/OS/app and result schema, pass/fail/blocked/unsupported, positive and negative assertions, stage budgets and retained parity. Do not claim native or acoustic/tactile evidence from simulation. Revert or disable the changed adapter/profile and restore prior qualified artifact if access, privacy, output or regression gates fail. No task marked accepted in this architecture branch.
