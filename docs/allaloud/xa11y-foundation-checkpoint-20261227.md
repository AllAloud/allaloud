# Registry foundation checkpoint — 2026-12-27

**Disposition: portable migration PASS; native integration HOLD.** This is a reversible development checkpoint on `integration/xa11y-upstream`, not a usable screen reader release. Main remains unchanged. No native hook, desktop query, speech, installer, fork, or upstream contact was performed. Do not merge or activate a reader from this checkpoint.

## Baseline and registry admission

Base `7a7a1a110748de99b1c5c8892ce20e033b324606`, Rust 1.99.0, Linux x86-64 (aiserver). Exact published sparse index and archive SHA-256 checked; all five 0.17.1 packages declare MIT, MSRV 1.88, not yanked. The upstream tagged LICENSE matches the existing MIT notice. IA2 IDL terms are retained separately. No restricted sources were opened.

| Package | Verified archive SHA-256 |
|---|---|
| xa11y | ab73975355f791fc8dea878afd3aca8f8284bbb40efcf166abbf331ba0607dbc |
| xa11y-core | 6ba78cc2d89e29bedaa9f77de89be0547d3f6f648e6a5610a843df1b3a2e5ece |
| xa11y-windows | 8ee84033059cbad747ff2d99c01bbb66d9ec9fd71b45ea545c27a2faffffb2ea |
| xa11y-macos | 9167f48e1f0a1d9ffb83cb55995bd1ef7b48d6e1adb35c586555b4cce316ef1f |
| xa11y-linux | bc10812619b84827fe81d1c108180b486f38891af47de976606ea2e5b50e08ad |

## Implemented and tested

- All five exact registry versions installed in the root manifest and lock; legacy vendor workspace membership removed, historical source and notices unchanged. No path or mixed xa11y dependency. `python3 .agents/scripts/check-xa11y-registry.py` verified the lock and 12 target/feature graphs (Linux x64, Windows x64/ARM64 MSVC, macOS ARM64, default/all/no-default). This is graph evidence, NOT native compilation evidence. The Windows crate introduces windows-rs 0.101 alongside app 0.62; these are distinct native bindings, not duplicate xa11y types. Do not pass their native handles across the boundary.
- `okur-model/src/element.rs`: registry landmark semantics preserve `Navigation`, `Main`, and unknown (no guess). Old captured role `Navigation` is upgraded only at the trace deserialization boundary; historical reference bytes are not rewritten.
- `okur-windows-model/src/ia2_data.rs` retains only the pre-existing MIT-derived IA2 serialized data schema and constants as application-owned data. No native COM implementation copied. Portable Windows model no longer depends on a provider. Retains exact snapshot decoding and replay, including historical browser attributes and relations.
- `okur-linux-model/src/trace_kind.rs`: retain application-owned trace event schema and document-read completion independently of registry `EventKind`. The new provider has no `DocumentLoaded`; never invent it from focus/structure invalidation. Explicit conversion of known provider events is available, but the native adapter is not yet wired. No Linux native claim.
- Named Win32 feature requirements (`Ole`, `Com_StructuredStorage`, `ProcessStatus`) now explicitly declared by AllAloud's Windows crates; they were previously supplied incidentally by the vendored Windows dependency. Windows GNU cross-check initially emitted 107 diagnostic errors; explicit features reduced to 47 remaining errors (mostly old private API call sites; native code not solved).
- Portable parity baseline 1,032 passed, 0 failed, 4 ignored. Registry checkpoint 1,035 passed, 0 failed, 4 ignored, including full historical corpus replay and three additional tests. Command: `cargo test --locked -p okur-core -p okur-runtime -p okur-model -p okur-windows-model -p okur-linux-model -p okur-corpus -p okur-ui-model`. Unlike native tests, this does not activate desktop functionality. Format check passed. All source edits limited to the integration branch; no fixture/evidence baseline changes.

## Established API gaps and admission map (next implementation)

Compared all five pristine 0.15.2 registry sources (archive checksums validated) with the baseline vendor source, then inspected the 0.17.1 public modules. Old import-only formatting/bounds lint and live-test suppression are not runtime modifications and should not be carried into a new fork. Source references below are historical, not instructions to merge.

| Historical source | Disposition and next action |
|---|---|
| `xa11y-core/src/{role,element,event,provider}.rs` and prior vendor façade/CLI edits | Replace with registry roles, semantic fields, text/range/event APIs. Only trace compatibility belongs in app. CLI/protocol modifications not needed for reader. |
| baseline `xa11y-windows/src/ia2.rs`, `uia_element.rs`; common `dbfad15a` additions | Registry provides public `Ia2Provider`, standard `Provider` and rich text/table semantics. Old `Ia2Node` is app snapshot data (moved); private native helpers `capture_chromium_*`, object chain/location/scroll, text state/position, and UIA focus/runtime-ID/window-text/list-item helpers **not exported**. Map to public providers with real identity/lifetime and privacy tests before replacing; don't simply copy old native implementation or return empty data. |
| Windows `415ba944` additions `uia_client.rs`, `uia_document_range.rs`, `uia_focus_observation.rs`, `uia_notification_fixture.rs`, `ia2.rs` | Review selected shared/native candidate contracts for bounded document capture, focus and notification identity, protected fields and recovery. Preserve reader policy in app; generic missing native primitives require minimal repro and upstream applicability decision. No private implementation wholesale merged. |
| macOS local candidate `83ac403f`, `xa11y-macos/src/{app_identity,ax,reader}.rs`, `exception_safe.m` and build changes | Public 0.17.1 provider already implements AX discovery, text/table and Chromium activation, plus bounded capture/events. Reconcile app-level ReaderSession lifecycle, permission/secure input, keyboard, events and native speech from approved source; verify actual Apple SDK and hardware. No unpublished local source added by this checkpoint. |
| `xa11y-linux/src/{atspi,events,lib,stub}.rs` | Upstream `LinuxProvider` public API replaces private `AtspiObject`, `AtspiTree`, `AtspiTextPosition`, `A11yStatus`, `subscribe_desktop_kinds`; old vendor fix includes AT-SPI event registration, separate fetch connection/deadlock avoidance, load complete. Measure new provider semantics; wire trace adapter without fictitious document completion. Linux is experimental, not a first beta target. |

Architecture decisions remain ADR 001: direct registry first; any native capability missing from public APIs must have minimal reproducible evidence and a review of local adapter vs upstream contribution, before requesting a fork. Old baseline remains available by exact commit; do not mix old and new family in a target graph. Native Windows x64/ARM64, Mac, Linux app compile, real audio, event lifecycle, permission/recovery, privacy and performance all remain unqualified. Keep existing tasks unchecked until full scope passes.
