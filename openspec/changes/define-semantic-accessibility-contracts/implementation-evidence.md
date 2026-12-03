# W0-CONTRACT / C0 evidence

Parent: cccc7b06c449c982dd7e7c83c7f200182eff123d.
Branch: openspec/implement-shared-semantic-contracts.
Evidence applies to the implementation on this branch, not a qualified native build.
Review: D0 pending. No archive, main merge, push or native support claim.

## Implementation and compatibility

See docs/allaloud/architecture/shared-semantic-contracts.md for the v1 API, ownership, migration examples and C1 handoff. All changes are additive except for the existing event queue internally carrying metadata and the legacy document epoch becoming permanently retired on exhaustion. No native providers, OS hooks, replay schemas, corpus files, legacy action behavior or preexisting assertions changed. No new dependencies or license changes. The existing localization test's exact literal allowlist gained structural Debug labels only; no checks were disabled.

## Portable acceptance coverage (not native acceptance)

| Obligation | Independent C0 fixture | Limit |
|---|---|---|
| AC-AA-OBJ-01 / API-01; C-NV-RUN-06, C-NV-AX-02/03 | scoped_identity_retirement_and_focus_independence; scope_missing_fields_never_authorize; facts_distinguish_unknown_absent_false_and_denial; checked_identity_sequence_overflow | Native identity issuance and registry retirement still provider-owned. |
| AC-AA-OBJ-02; C-NV-AX-04 | bounded_fake_relationship_walk_distinguishes_loaded_and_total; partial_result_is_budgeted_revision_scoped_and_cancelled | Synthetic cyclic traversal and partial results; native tree fidelity unqualified. |
| AC-AA-OBJ-03 / API-02 | metadata_independent_sources_and_clock_validation; live_metadata_is_preserved_on_original_bounded_queue; typed_admission_distinguishes_dispositions | Metadata preserved, no C1 causal arbitration or native event equivalence claim. |
| AC-AA-OBJ-04 / API-03; C-NV-NAV-02/03; C-NV-SEC-04 | request_failures_explicit_and_permission_fail_closed; queued_action_cancelled_before_dispatch_barrier; in_flight_action_cancellation_never_verified_effect; fake_provider_stale_before_dispatch_unknown_after_deadline_and_no_retry; observed_effect_is_target_specific_and_legacy_bool_is_not_success; consent_binds_content_target_request_and_expiry; typed_action_port_effect_and_retirement | Native dispatch, effects and consent broker unqualified; owner evidence is trusted, no automatic retry. |
| C-NV-TXT-21 | unicode_fixture_all_coordinate_boundaries; independent_utf16_oracle_and_generated_boundaries; legacy_text_golden_and_selection_uncertainty | Exact numeric conversion only; no provider-native range interpretation, grapheme navigation or native text fidelity claim. |
| C0 ingress/privacy/compatibility | live_metadata_is_preserved_on_original_bounded_queue; document_epoch_exhaustion_never_wraps; inherited saturated stream, worker fault, mouse storm and stale-page regressions; redacted Debug and legacy JSON fixture | Full native protected focus handling, semantic revalidation at dequeue, byte cap and coalescing are C1. Legacy serialization must not be exported to diagnostics. |

These are scoped portable assertions, not full acceptance-catalog rows. Native UIA/IA2/MSAA/Java/AX/AT-SPI qualification, actual focus and modal operations, provider registry capacity and real-user tests remain not run. Canonical acceptance-catalog status and historical checkbox lines remain unchanged pending integration-owner review.

## Environment and baseline

Linux x86_64 aiserver, pinned toolchain, offline Cargo registry, dedicated worktree target, no dependency downloads. Build jobs capped at two, incremental disabled, dev debuginfo disabled. Full workspace baseline command blocked by missing GTK4 development pkg-config file; no system changes made.

Portable command:
```
cargo test --locked --offline -p okur-core -p okur-runtime -p okur-ui-model -p okur-model -p okur-windows-model -p okur-linux-model -p okur-corpus -p xa11y-core
```

Parent result: 1371 passed, 0 failed, 9 ignored. Exact generated parity baseline assertions passed for both IA2 and AT-SPI. IA2: 12818/13414; AT-SPI: 12549/13414; each 392 accepted divergences and zero scenario errors. Corpus manifests and historical expectations preserved.

## C0 regression run

Portable suite: 1393 passed, 0 failed, 9 ignored (+22 tests). The initial run's 19 new core tests passed, but the catalog check rejected non-user-facing redacted Debug labels; the exact identifiers were registered and the suite passed. No historical test expectations changed. The final two lint refinements (inline consent proof rationale and equivalent collapsed completion condition) are subject to the repeat validation recorded below.

Independent replay report after C0:
| API | Speech history | Synthesizer input | Accepted divergences | Scenario errors |
|---|---:|---:|---:|---:|
| IA2 | 12818/13414 | 12487/13480 | 392 | 0 |
| AT-SPI | 12549/13414 | 12238/13480 | 392 | 0 |

The historical per-step baseline checks passed. This is recorded behavior, not native qualification.

## Measured performance and allocation assessment

Synthetic test binary on aiserver, 100000 iterations, dev profile, debuginfo disabled. Two runs, integer nanosecond means; no contention or physical latency claim.

| Metric | Measured |
|---|---:|
| Scope / ObjectRef / RevisionRef | 56 / 56 / 64 bytes |
| LiveMetadata / RequestMeta / TextRange | 320 / 304 / 88 bytes |
| CancellationToken / Admission | 8 / 16 bytes |
| Legacy AccessibilityEvent / LiveEnvelope / QueuedEvent | 1840 / 2160 / 2192 bytes |
| Scoped revision match | 42–43 ns |
| Cancellation check / checked identity increment | 2 / 2 ns |
| Legacy admission conversion / fact adapter | 0–1 / 1 ns |
| Envelope construction (small mouse event) | 231–235 ns |

The 320-byte inline live metadata costs roughly 80 KiB at a 256-item queue, plus alignment/queue bookkeeping. Metadata and scope checks allocate nothing; payloads move into the original queue. Cancellation introduces one shared atomic allocation per request. Consent proof and continuation are deliberately inline rather than separately allocated; allocation assessment is source inspection, not heap-profiler measurement. Legacy AOM/text adapters borrow data. The existing paused-consumer fixture measured legacy unbounded 10000 accepted/queued vs bounded 256 accepted/queued; enqueue p50/p95/p99 638/4267/7222 ns vs 399/400/2102 ns. This is a mode comparison, not a before/after C0 latency regression benchmark. Actual native timings, queue byte budget, contention and long-duration profiling remain unqualified.

## Rollback and review

D0 may integrate only after reviewing the public API, acceptance limitations and final test log. Roll back this isolated C0 implementation by reverting its commits as a unit; no persisted schema migration, native state migration or new dependency is needed. Do not reset shared branches or other agents' worktrees.

## Final verification — implementation SHA 7c91d6257ec0d7b691332a0909a5d8dfdff5b100

Repeat after the final lint refinements: **1393 passed, 0 failed, 9 ignored**, exit 0. The two initial lint findings were resolved with a documented inline consent proof (avoids heap indirection) and equivalent short-circuit condition for atomic completion. Both the strict lint and repeat portable test commands passed on the exact committed implementation. The follow-up evidence commit changes documentation only.

| Gate | Result |
|---|---|
| Portable tests, eight packages, locked/offline, no-fail-fast | PASS; 1393 passed, 0 failed, 9 ignored |
| Portable Clippy, same eight packages, --all-targets --all-features -- -D warnings -D clippy::indexing_slicing -D clippy::string_slice | PASS, exit 0 |
| cargo fmt --all -- --check | PASS |
| openspec validate --all --strict | PASS 29/29 |
| Architecture reconciliation validator | PASS; 129 canonical capabilities, 331 crosswalk rows, 429 acceptance references, zero dangling refs, DAG valid |
| Reference separation and whitespace | PASS |
| Changed-file source safety scan (10 Rust files; no unwrap/expect/panic/todo/unimplemented/dbg) | PASS |
| Full workspace / native builds | BLOCKED at baseline by missing gtk4.pc; GTK4 still unavailable. Not a test failure of C0 and not a workspace pass. |
| PowerShell-only full source/layer/structure gates | NOT RUN; pwsh absent. Changed-file scan above is a limited substitute, not a full gate pass. |
| Native lab, physical macOS/Windows, braille hardware, real user, ignored long-duration soak | NOT RUN; remain separately owned. |

Logs on aiserver: /tmp/allaloud-c0-portable-baseline.log, /tmp/allaloud-c0-portable-release.log, /tmp/allaloud-c0-clippy-strict.log, /tmp/allaloud-c0-spec-final.log, /tmp/allaloud-c0-reconciliation-final.json. Temporary logs are supplementary; results retained here. Rust/Cargo 1.99.0, no manifest/lockfile/corpus differences. Available disk after verification approximately 7.5 GiB. D0 review still required before integration, native migrations or archive.

## Independent architecture review correction — 2026-12-03

Reviewed parent: 52e9834c425f65df4d713ab50e32b5f57dca2c63. Correction in the same dedicated worktree and branch. The prior implementation allowed weaker ScopeMatch policies to ignore explicit revision metadata. ScopeState::matches now conjunctively validates the target, selected minimum policy, every supplied object/text revision, the independently resolved object and document lifetime. Missing required revision kinds, stale supplied revisions, mismatched objects and contradictory references fail closed. Object identity remains independent of focus where focus matching was not requested. RequestMeta validation, dispatch, live metadata and query completion inherit this check. Revision-bearing live metadata must identify its object explicitly.

Explicit request revisions are accepted for Object targets or Root traversal with a resolved anchor inside the exact root/document, not ambiguous Session/Provider/Window targets. Continuations require Object/Root, bind both supplied revision domains to the anchor, preserve policy, and require the exact continuation object revision on the next request even under a weak policy, so dispatch rechecks it after resume. Edit requires text revision; Select requires at least one revision (object or text); actual text selection/routing/structural/provider-specific operation policy remains C1. Action completion requires independent current postcondition evidence for each supplied revision domain, permitting a same-target nonregressing revision advance. These pre-migration API constraints are documented for D0 acceptance.

Eight new portable regression tests (all PASS):
- explicit_revisions_are_conjunctive_under_every_matching_policy (all nine policies; missing, stale, and changed current revisions)
- contradictory_revision_metadata_and_wrong_targets_fail_closed (foreign object and inconsistent snapshot; root anchor and broad target constraints)
- request_validation_and_dispatch_reject_stale_explicit_constraints
- live_metadata_rejects_stale_or_unbound_revisions_under_all_policies
- continuation_cannot_drop_or_weaken_revision_anchor_at_dispatch (object/root traversal, stale revision after resume, missing or contradictory metadata)
- weak_policy_query_completion_still_fences_both_explicit_revisions
- revision_sensitive_actions_require_minimum_evidence_before_dispatch
- action_effect_cannot_omit_supplied_revisions_but_may_advance_them

| Gate | Correction result |
|---|---|
| Portable locked/offline regression (same eight packages; existing target cache) | PASS: 1401 passed, 0 failed, 9 ignored; +8 vs reviewed parent, +30 vs integrated starting baseline |
| Strict Clippy, same eight packages, all targets/features, warnings and indexing/string-slicing denied | PASS, exit 0 |
| Formatting | PASS |
| OpenSpec strict | PASS, 29/29 |
| Architecture reconciliation | PASS |
| Changed-file source safety scan | PASS, 4 Rust files; no forbidden panic/unwrap calls |
| Whitespace and reference separation | PASS |
| Corpus and manifest/lockfile diffs | None |
| Full workspace and PowerShell-only gates | Not rerun; prior environment blockers (GTK4 development package and pwsh absence) remain outside C0 |
| Native/physical/ignored soak | Not run; no qualification claim |

Direct corrected-build replay report:
| API | Speech history | Synthesizer input | Accepted divergences | Scenario errors |
|---|---:|---:|---:|---:|
| IA2 | 12818/13414 | 12487/13480 | 392 | 0 |
| AT-SPI | 12549/13414 | 12238/13480 | 392 | 0 |

Both inherited parity tests and the corpus manifest check passed without changing the corpus or fixtures. No new dependencies, native code changes, or other worktree changes. Existing cache reused; no additional build directory. Logs: /tmp/allaloud-c0-correction-test.log, /tmp/allaloud-c0-correction-clippy.log, /tmp/allaloud-c0-correction-parity.log, /tmp/allaloud-c0-correction-openspec.log, /tmp/allaloud-c0-correction-reconciliation.json.

The shared-interface reference now includes mandatory C1 acceptance requirements for sanitized protected lifecycle/control messages (prioritized invalidation/fail-open and canary checks), actual native owner/broker enforcement (permit non-Send/non-Sync is not owner authentication, no duplicate dispatch or query-as-mutation, one terminal status, in-flight charge retained), and real pre-allocation count/byte budgeting (checked reservation/release and high-water evidence). These are deliberately not represented as implemented C1 behavior. C0 does not implement a native cursor registry, authenticate an owner snapshot, or prove native effects; C1/native owners must enforce these requirements. No change to canonical composite acceptance checkboxes or archive; D0 review remains required.
