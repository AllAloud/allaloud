# Upstream `xa11y` PR #799 / #800 Adoption & Measurement Plan (2026-12-30)

## 1. Registry & Upstream Verification Snapshot (2026-12-30)

Queried crates.io and `xa11y/xa11y` directly before making any dependency decision (per [ADR 001](../../openspec/adr/001-xa11y-upstream-first.md)):

| Artifact | Verified Value | Status |
|---|---|---|
| `xa11y` (crates.io) | `0.17.2` (published `2026-12-29T03:26:42Z`) | Latest published |
| `xa11y-core` (crates.io) | `0.17.2` (published `2026-12-29T03:25:00Z`) | Latest published |
| `xa11y-windows` (crates.io) | `0.17.2` (published `2026-12-29T03:25:36Z`) | Latest published |
| `xa11y-macos` (crates.io) | `0.17.2` (published `2026-12-29T03:25:34Z`) | Latest published |
| `xa11y-linux` (crates.io) | `0.17.2` (published `2026-12-29T03:26:05Z`) | Latest published |
| Latest GitHub tag (`xa11y/xa11y`) | `v0.17.2` (`9bacc9afa3ce`) | Predates PR #799 / #800 |
| Upstream authored commit (PR #799) | `489d48516e01151ce597231730e580b9fbeac47a` | Ancestor of `main` |
| Upstream maintainer merge (PR #800) | `ba0f4f27eca9f97cf428f36c6078380e973d4389` (`2026-12-30T19:25:52Z`) | Merged on `main`, **unreleased** on crates.io |

### Disposition under ADR 001
Because **no official crates.io release containing `ba0f4f27eca9f97cf428f36c6078380e973d4389` exists yet**, AllAloud leaves `Cargo.toml` and `Cargo.lock` strictly pinned to unmodified crates.io `xa11y* = "=0.17.2"` (all 5 family crates matched). No temporary Git dependency, local vendor tree, or fork override is introduced.

## 2. Upstream Delta Inspected in PR #800 (`ba0f4f27`)

Files changed in `ba0f4f27eca9f97cf428f36c6078380e973d4389`:
- `xa11y-macos/src/event_plan.rs` (`+451/-0`): declarative `Notification::emissions` table mapping each macOS AX notification (`AXFocusedUIElementChanged`, `AXValueChanged`, `AXTitleChanged`, `AXLiveRegionChanged`, `AXMenuOpened`, `AXMenuClosed`, etc.) to exact `xa11y_core::EventKind` emissions and `RoleClass` predicates.
- `xa11y-macos/src/ax.rs` (`+112/-134`): `AXObserver` registration registers **only** the AX notifications required by `EventFilter`, and the callback skips expensive `snapshot_element` calls when the notification + role cannot emit any requested `EventKind`.
- `xa11y-macos/src/lib.rs` (`+2/-0`) and `tests/suites/python/test_event_kinds.py` (`+55/-0`).

### What PR #800 Solves vs. What Remains Local
- **Solved once released (`>=0.17.3` or `0.18.0`)**:
  - Filtered `xa11y-macos` event subscriptions (e.g. requesting `FocusChanged` + `MenuOpened`/`MenuClosed` + `LiveRegionChanged` only) will no longer register noisy `AXValueChanged` / `AXTitleChanged` observers or invoke full AX target snapshots on unwanted notifications.
- **Not yet solved by PR #800 alone (must stay local until upstream pre-read privacy lands)**:
  - Pre-read privacy classification before reading `AXTitle`/`AXValue`/`AXDescription` on `AXSecureTextField` / `IsSecureEventInputEnabled()` (still tracked in [upstream-xa11y-privacy-metadata-proposal-20261229.md](upstream-xa11y-privacy-metadata-proposal-20261229.md)). Therefore `MacPerAppSubscriptions` MUST NOT switch to content-bearing `xa11y-macos` snapshots until upstream also adopts pre-read privacy or metadata-only invalidation events; only the metadata-filtered observer path can be evaluated for consolidation once `0.17.3+` ships.

## 3. Ready Integration & Verification Checklist (Trigger: Next Official Crates.io Release)

When all 5 matching crates (`xa11y`, `xa11y-core`, `xa11y-windows`, `xa11y-macos`, `xa11y-linux`) publish a new matching version `<V>` whose release tag includes `ba0f4f27eca9f97cf428f36c6078380e973d4389`:

1. **Atomic family bump**: Update all five exact pins in root `Cargo.toml` from `=0.17.2` to `=<V>`, regenerate `Cargo.lock`, and run source/registry provenance checks (`scripts/check-sources.*`).
2. **Diff audit**: Review `xa11y-macos`, `xa11y-windows`, `xa11y-linux`, and `xa11y-core` changes between `v0.17.2` and `v<V>` for any eager password-value reads or behavioral changes.
3. **Matched before/after native measurement (macOS Apple Silicon, `--release`)**:
   - Stimulus A (idle + typing burst in owned `AllAloudBetaFixture.app` with `EventFilter::kinds([FocusChanged])`): measure `AXObserver` callback count, target snapshots triggered, idle CPU %, and p50/p95/p99 notification-to-dispatch latency on `0.17.2` vs `<V>`.
   - Stimulus B (rapid 500-event value-mutation storm on background control while subscribed only to focus/window events): verify zero unwanted snapshots and bounded queue memory.
   - Stimulus C (password/secure-input negative control): assert zero password canary bytes in any event payload or log.
4. **Selective retirement**: Only after semantic parity and pre-read privacy checks pass on `<V>`, evaluate retiring redundant metadata-only notification filtering code in `crates/allaloud-macos/src/reader_native.m` while preserving pre-read `AXSecureTextField` / `IsSecureEventInputEnabled()` guards.
5. **Full matrix**: Re-run all 7 hosted CI jobs, local macOS `--release` labs, and Windows 11 ARM64 VM labs before committing.

## 4. Additional Upstream Opportunity Identified in This Milestone

- **Generic Table Semantics in `xa11y-macos` / `xa11y-windows`** (see also [upstream-xa11y-navigation-candidates-20261230.md](upstream-xa11y-navigation-candidates-20261230.md)):
  - Exposing non-sensitive structural table attributes (`row_index`, `col_index`, `row_span`, `col_span`, `row_count`, `col_count`, `header_scope`) on `xa11y_core::Node` (strictly gated behind pre-read privacy checks) would allow screen readers and accessibility tools on both AX (`AXRowIndexRange`/`AXColumnIndexRange`) and UIA (`GridItemPattern`/`GridPattern`) to build consistent table models without platform-specific attribute readers.
  - Drafted for future owner review only; **no unsolicited upstream PR or maintainer outreach performed**.
