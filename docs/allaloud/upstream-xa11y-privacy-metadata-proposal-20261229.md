# Upstream `xa11y` Pre-Read Sensitivity & Metadata-Only Event RFC & Verified Patch (2026-12-29)

- **Status**: Implementation-quality multi-backend RFC + verified patch (`xa11y-core`, `xa11y-macos`, `xa11y-windows` against published `xa11y` **0.17.2**).
- **Verified Patch Artifact**: [`docs/allaloud/patches/xa11y-0.17.2-pre-read-privacy.patch`](patches/xa11y-0.17.2-pre-read-privacy.patch) (`10 files changed, 675 insertions(+), 56 deletions(-)`, SHA-256 `06df5f470fbc3820906d2cef18b5bda5ffa2f748947e2921ff7c6380a4118f4d`).
- **Governance**: Follows [ADR 001](../../openspec/adr/001-xa11y-upstream-first.md). **Not submitted upstream** and **not forked** — AllAloud remains strictly pinned to unmodified crates.io `xa11y* = 0.17.2` across all 12 target/feature matrices. Submit upstream only after explicit owner approval.
- **Related checkpoints**: [xa11y 0.17.2 subscription checkpoint](xa11y-subscription-0172-checkpoint.md), [Closed-Beta P0 Acceptance Ledger](closed-beta-acceptance-ledger-20261229.md).

## 1. Problem Statement — Proven Pre-Read Leak Audit in `xa11y 0.17.2`

`xa11y 0.17.2` provides bounded per-application event streams (`SubscribeOptions::kinds`, `SubscribeOptions::buffer`, `Event::sequence`, `Subscription::dropped()`, `RecvStatus::Disconnected`). However, **every subscription mode — including narrow window-only subscriptions (`["window_opened", "window_closed"]`) — still prefetches content-bearing attributes inside the native event callback before caller filtering or sensitivity classification**:

1. **Windows UIA desktop-root `WatchHandler` & `EventState` (`xa11y-windows-0.17.2/src/uia.rs`)**:
   - Even `App::subscribe_with(SubscribeOptions::new().kinds(["window_opened", "window_closed"]))` registers `WatchHandler` on the **desktop root** (`TreeScope_Subtree`) using `BATCH_PROPERTIES` (`uia.rs:4025–4029, 4414–4437`), which bundles `UIA_ValueValuePropertyId`, `UIA_NamePropertyId`, `UIA_FullDescriptionPropertyId`, `UIA_HelpTextPropertyId`, and `BATCH_PATTERNS` (`UIA_ValuePatternId`) into the **same `IUIAutomationCacheRequest`** as `UIA_IsPasswordPropertyId`.
   - `WatchHandler::HandleAutomationEvent` (`uia.rs:9955, 10281`) and `EventState::snapshot()` (`uia.rs:9457–9475`) call `sender.BuildUpdatedCache(self.cache.get(dpi))` and `snapshot_or_log(el)` **inside the COM callback before returning to the caller**. Discarding `Event::target` after delivery is **not** pre-read privacy.
   - `uia.rs:3754` silently degrades an unreadable/failed `CachedIsPassword()` read to `false` (`unwrap_or(FALSE) == TRUE`), classifying unknown controls as ordinary.
   - `get_value()` (`uia.rs:7885–7900`) queries `ValuePattern.CurrentValue()` even when `password == true`, relying only on providers throwing `UIA_E_INVALIDOPERATION` *after* the getter runs.
2. **Windows IA2 (`xa11y-windows-0.17.2/src/ia2/mod.rs:657–660`, `ia2/events.rs:211–214`)**:
   - `snapshot()` reads `get_accState` + `ia2_states` and then unconditionally invokes `get_accName` (658), `get_accValue` (659), and `get_accDescription` (660) without checking `STATE_SYSTEM_PROTECTED` (`0x2000_0000`), `IA2_STATE_PROTECTED`, or failed state reads.
3. **macOS AX (`xa11y-macos-0.17.2/src/ax.rs`)**:
   - `BatchAttrs::fetch()` (`ax.rs:2064–2070`) includes `"AXValue"` in the same `AXUIElementCopyMultipleAttributeValues` Mach IPC call as `"AXRole"` and `"AXSubrole"`, fetching `AXValue` *before* `is_password(role, subrole)` (`ax.rs:4166`) is evaluated and without consulting `IsSecureEventInputEnabled()`.
   - `handle_ax_notification` (`ax.rs:7740–7798`) runs full `build_snapshot_data()` on every notification regardless of `SubscribeOptions::kinds` or control sensitivity, storing `AXValue` in both `raw["AXValue"]` and `ElementData.value`.
   - `MacOSProvider::subscribe_impl()` (`ax.rs:8007–8075`) registers all 17 `AXObserver` notifications unconditionally instead of narrowing to requested `kinds`.

**AllAloud production mitigation (implemented today)**: Because `xa11y 0.17.2` prefetches `BATCH_PROPERTIES` even for window-only subscriptions, AllAloud moved `WindowsXa11yMetadataSubscriptions` strictly under `#[cfg(test)]` and replaced production Windows runtime subscriptions with kernel-PID-scoped zero-value `SetWinEventHook` (`WindowsWinEventMetadataSubscriptions` in `crates/okur-windows/src/runtime_adapter.rs`), which reads **zero** UIA/MSAA/COM/GetWindowText/SendMessage values inside the callback. AllAloud remains on published registry `xa11y* = 0.17.2` until an upstream release lands this contract.

## 2. Concise Upstream RFC (Generic, Non-Breaking, Maintainer-Compliant)

This design serves **all** accessibility consumers (screen readers, assistive-technology coordinators, low-overhead invalidation watchers, privacy-regulated automation), not only AllAloud. It is 100% backward-compatible because `SubscribeOptions` and `Event` are already `#[non_exhaustive]` and `EventTargetPolicy::default()` is `FullSnapshot`.

### Alignment with `xa11y/AGENTS.md` Engineering Tenets

- **Tenet 1 (No silent fallbacks)**: `Provider::subscribe_with_policy` delegates `FullSnapshot` to `subscribe_kinds(...)` and returns `Err(Error::Unsupported { feature: "event:target_policy=..." })` for `RedactSensitiveBeforeRead` and `MetadataOnly` on any backend that has not implemented pre-read gating (e.g. `xa11y-linux` AT-SPI until implemented, or `MockProvider`). Never silently downgrades to `FullSnapshot`.
- **Tenet 6 (Structured diagnosis)**: Unsupported policies and invalid options fail with explicit `Error::Unsupported` / `Error::InvalidActionData` names.
- **`cargo xtask check-macos-ffi` compliance**: All new macOS Carbon/HIToolbox calls (`IsSecureEventInputEnabled()`) are placed inside a `safe_is_secure_event_input_enabled()` `@try/@catch` C wrapper in `xa11y-macos/src/exception_safe.m` (with `Carbon.framework` linked in `xa11y-macos/build.rs`), never called directly from Rust.
- **Bindings parity (`cargo xtask check-bindings-parity`)**: Both `EventTargetPolicy` and `TargetSensitivity` use `snake_case` serde names (`full_snapshot`, `redact_sensitive_before_read`, `metadata_only`; `ordinary`, `protected`, `unknown`) and `#[non_exhaustive]` for straightforward Python/JS exposure in a follow-up binding PR (or same PR if maintainers prefer).

### Public API Surface (`xa11y-core`)

1. **`EventTargetPolicy`** (default `FullSnapshot`):
   - `FullSnapshot`: exact `0.17.2` behavior.
   - `RedactSensitiveBeforeRead`: two-phase read. Backends inspect pre-read metadata (`IsPassword`, `STATE_SYSTEM_PROTECTED`/`IA2_STATE_PROTECTED`, `AXSecureTextField`, `IsSecureEventInputEnabled()`) first. If `TargetSensitivity::Protected` or `TargetSensitivity::Unknown`, backends **must not** call `Value`, `Name`, `Description`, `HelpText`, `RawAttributes`, `TextChanged` delta, or `SelectedTextChanged` getters; emit `Event::target = None` with populated `Event::source_meta`.
   - `MetadataOnly`: zero content acquisition in the event callback (`Event::target = None`). Delivers `kind`, `app_pid`, `app_name`, `sequence`, `timestamp`, and `Event::source_meta`.
2. **`TargetSensitivity`**: `Ordinary | Protected | Unknown` (`#[default] Unknown`; `should_withhold_value()` is true for both `Protected` and `Unknown`).
3. **`EventSourceMeta`**: `native_window_handle: Option<u64>`, `element_identity: Option<String>`, `role: Option<Role>`, `sensitivity: TargetSensitivity`.
4. **`SubscribeOptions::target_policy(EventTargetPolicy)`** + **`Provider::subscribe_with_policy(&self, element, kinds, policy)`**.

### Multi-Backend Implementation Summary

| Crate | Changes Included in Verified Patch |
| --- | --- |
| `xa11y-core` | `TargetSensitivity`, `EventSourceMeta`, `Event::source_meta`, `EventTargetPolicy`, `SubscribeOptions::target_policy`, `Provider::subscribe_with_policy` (Tenet 1 `Error::Unsupported` default), `subscribe_with` routing, + 2 unit tests (unsupported backend refusal + 7-field instrumented zero-read proof). |
| `xa11y-macos` | `Carbon` link (`build.rs`), `safe_is_secure_event_input_enabled()` (`exception_safe.m`), `classify_ax_sensitivity`, `ax_notifications_for_kinds` narrowing `AXObserverAddNotification`, pre-read policy gating in `handle_ax_notification`, `Provider::subscribe_with_policy`, + 3 unit tests. |
| `xa11y-windows` | `METADATA_ONLY_PROPERTIES` (strictly excluding `Value`, `RangeValue`, `Name`, `FullDescription`, `HelpText` and ZERO patterns), `create_metadata_only_cache_request` used for desktop-root `WatchHandler` and non-`FullSnapshot` subscriptions, `classify_uia_sensitivity` (no `unwrap_or(FALSE)` degradation), `classify_ia2_sensitivity` (`STATE_SYSTEM_PROTECTED` / `IA2_STATE_PROTECTED` before `get_accName`/`get_accValue`/`get_accDescription`), `Provider::subscribe_with_policy`, + 3 unit tests. |
| `xa11y-linux` | Intentionally untouched in initial patch — inherits `Provider::subscribe_with_policy` default returning `Error::Unsupported` per Tenet 1 until AT-SPI2 pre-read `ATSPI_STATE_PROTECTED` gating is added. |

## 3. Offline Multi-Platform Verification Results (2026-12-29)

Verified against a disposable git workspace initialized from unmodified published crates.io `xa11y-{core,macos,windows}-0.17.2` (deleted immediately after exporting `docs/allaloud/patches/xa11y-0.17.2-pre-read-privacy.patch`):

| Platform & Command | Result |
| --- | --- |
| **macOS Apple Silicon** — `cargo clippy --offline -p xa11y-core -p xa11y-macos --lib -- -D warnings` | **PASS (0 warnings)** |
| **macOS Apple Silicon** — `cargo test --offline -p xa11y-core --lib` | **513/513 PASS** (`13/13` `event_provider::tests`, including `unsupported_backend_refuses_non_default_target_policy_without_fallback` and 7-field `target_policy_proves_zero_getter_calls_for_all_sensitive_fields`) |
| **macOS Apple Silicon** — `cargo test --offline -p xa11y-macos --lib -- classify_ax_sensitivity... ax_notifications_for_kinds... safe_secure_event_input...` | **3/3 new tests PASS** (`100/103` total lib tests; the 3 upstream failures are pre-existing macOS 26+/27 Screen Recording permission tests, which AllAloud intentionally never grants) |
| **Windows 11 ARM64 VM** — `cargo clippy --offline -p xa11y-core -p xa11y-windows --lib -- -D warnings -A clippy::chunks_exact_to_as_chunks` | **PASS (0 warnings in all modified files**; only pre-existing rust 1.100 lint in untouched upstream `xa11y-windows/src/screenshot.rs:224`) |
| **Windows 11 ARM64 VM** — `cargo test --offline -p xa11y-core --lib event_provider::tests` | **13/13 PASS** |
| **Windows 11 ARM64 VM** — `cargo test --offline -p xa11y-windows --lib -- metadata_only_cache classify_uia_sensitivity ia2_sensitivity` | **3/3 new tests PASS** (`metadata_only_cache_excludes_value_name_description_and_help`, `classify_uia_sensitivity_never_degrades_unreadable_password_to_ordinary`, `ia2_sensitivity_withholds_protected_and_unknown_before_value_or_name_reads`) |
| **Upstream `xa11y/xa11y` `main` (`9bacc9afa3cee72f10b66f1ce41aa03158c8f33f`, `v0.17.2`)** — `git apply --check` + `cargo xtask check-macos-ffi` | **PASS** (zero-conflict clean apply at repo root; `OK: xa11y-macos/src/ax.rs and ax/rich.rs use only safe_* CF/AX wrappers (37 forbidden symbols checked)`); verified zero overlapping open issues or PRs on `xa11y/xa11y` (only unrelated open issue `#790`) |

## 4. Ready-to-Submit Upstream PR Title, Body & Commands (For Owner Review Only — DO NOT RUN WITHOUT APPROVAL)

- **Proposed PR Title**: `feat(events): add EventTargetPolicy for pre-read sensitivity & metadata-only subscriptions`
- **Proposed PR Summary**:
  - Backwards-compatible addition (`EventTargetPolicy::FullSnapshot` remains the default on `#[non_exhaustive]` `SubscribeOptions`).
  - Fixes pre-read password/protected value prefetch in Windows UIA desktop-root `WatchHandler` / `EventState`, Windows IA2 `snapshot()`, and macOS AX `BatchAttrs` + `handle_ax_notification`.
  - Honors Tenet 1 (`Provider::subscribe_with_policy` returns explicit `Error::Unsupported` on backends without pre-read gating such as `xa11y-linux` and `MockProvider`) and `cargo xtask check-macos-ffi` (`safe_is_secure_event_input_enabled` in `exception_safe.m`).
  - Includes instrumented 7-field zero-getter-call tests in `xa11y-core` plus platform unit tests in `xa11y-macos` and `xa11y-windows`.

When the owner explicitly authorizes contributing this upstream to `xa11y/xa11y`:

```bash
# 1. Clone clean upstream xa11y in a separate directory (never inside AllAloud):
git clone https://github.com/xa11y/xa11y.git /tmp/xa11y-pr-prep
cd /tmp/xa11y-pr-prep
git checkout -b feat/event-target-policy-pre-read-privacy

# 2. Apply the verified patch directly at repo root (verified cleanly on main 9bacc9af):
git apply /Users/ais/Projects/allaloud/docs/allaloud/patches/xa11y-0.17.2-pre-read-privacy.patch

# 3. Run upstream repository xtask guards, bindings parity, and workspace tests:
cargo xtask check-macos-ffi
cargo xtask check-bindings-parity
cargo test --workspace

# 4. Open RFC discussion / draft PR only after owner review:
# gh pr create --draft --repo xa11y/xa11y \
#   --title "feat(events): add EventTargetPolicy for pre-read sensitivity & metadata-only subscriptions" \
#   --body-file /Users/ais/Projects/allaloud/docs/allaloud/upstream-xa11y-privacy-metadata-proposal-20261229.md
```

## 5. Attribution & Licensing

- Derived against MIT-licensed `xa11y` 0.17.2 (`https://github.com/xa11y/xa11y`).
- AllAloud contains **no** vendored fork or modified `xa11y` crate; `.agents/scripts/check-xa11y-registry.py` enforces published `crates.io` `0.17.2` across every workspace target and feature matrix.
