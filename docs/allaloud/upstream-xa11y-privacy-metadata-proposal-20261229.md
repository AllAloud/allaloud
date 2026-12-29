# Upstream `xa11y` Pre-Read Sensitivity & Metadata-Only Event Proposal (2026-12-29)

- **Status**: Verified source-level proposal and disposable-copy proof against published `xa11y` **0.17.2** (`xa11y-core`, `xa11y-windows`, `xa11y-macos`).
- **Governance**: Follows [ADR 001](../../openspec/adr/001-xa11y-upstream-first.md). **Not submitted upstream** and **not forked** — AllAloud remains strictly pinned to unmodified crates.io `xa11y* = 0.17.2`. Submit upstream only with explicit owner approval.
- **Related checkpoint**: [xa11y 0.17.2 subscription checkpoint](xa11y-subscription-0172-checkpoint.md).

## 1. Problem Statement (Exact `xa11y 0.17.2` Audit)

`xa11y 0.17.2` delivers bounded per-application event streams (`SubscribeOptions::kinds`, `SubscribeOptions::buffer`, `Event::sequence`, `Subscription::dropped()`, `RecvStatus::Disconnected`). However, every backend still reads target element **values/text** unconditionally inside the event callback *before* checking whether the target is a password/protected or unclassifiable control:

1. **Windows UIA (`xa11y-windows-0.17.2/src/uia.rs`)**:
   - `BATCH_PROPERTIES` (`uia.rs:4025–4029`, `4414–4437`) bundles `UIA_ValueValuePropertyId` in the **same `IUIAutomationCacheRequest`** as `UIA_IsPasswordPropertyId`.
   - `EventState::snapshot()` (`uia.rs:9457–9475`) calls `sender.BuildUpdatedCache(self.cache.get(dpi))`, which issues a cross-process COM `ValuePattern.Value` prefetch *before* `CachedIsPassword()` is inspected at `uia.rs:3754`.
   - `uia.rs:3754` degrades an unread/failed `CachedIsPassword()` to `false` (`unwrap_or(FALSE) == TRUE`), treating unknown sensitivity as ordinary.
   - `get_value()` (`uia.rs:7885–7900`) reads `UIA_ValueValuePropertyId` / `ValuePattern.CurrentValue()` even when `password == true`, relying only on `value_pattern_text` swallowing `UIA_E_INVALIDOPERATION` *after* the provider getter has already executed. Custom or web-backed password fields that do not raise `UIA_E_INVALIDOPERATION` disclose their value into `ElementData.value`.
2. **Windows IA2 (`xa11y-windows-0.17.2/src/ia2/mod.rs:657–660`, `ia2/events.rs:211–214`)**:
   - `snapshot()` reads `get_accState` + `ia2_states` on line 657 and then unconditionally calls `get_accName` (658), `get_accValue` (659), and `get_accDescription` (660) without checking `STATE_SYSTEM_PROTECTED` (`0x2000_0000`), `IA2_STATE_PROTECTED`, or missing state flags.
3. **macOS AX (`xa11y-macos-0.17.2/src/ax.rs`)**:
   - `BatchAttrs::fetch()` (`ax.rs:2064–2070`) includes `"AXValue"` in the single `AXUIElementCopyMultipleAttributeValues` IPC call alongside `"AXRole"` and `"AXSubrole"`, reading `AXValue` *before* `is_password(role, subrole)` (`ax.rs:4166`) is evaluated and without consulting `IsSecureEventInputEnabled()`.
   - `ax_observer_callback` / `handle_ax_notification` (`ax.rs:7740–7798`) calls `build_snapshot_data()` on every notification regardless of requested `SubscribeOptions::kinds` or control sensitivity, and stores `AXValue` in both `raw["AXValue"]` (`ax.rs:5044`) and `ElementData.value` (`ax.rs:5058`).
   - `MacOSProvider::subscribe_impl()` (`ax.rs:8007–8075`) registers all 17 `AXObserver` notifications unconditionally rather than narrowing by `SubscribeOptions::kinds`.

Because of these three pre-read paths, privacy-sensitive accessibility consumers (screen readers, assistive-technology coordinators, low-overhead invalidation watchers) currently cannot subscribe to focus, value, or text events via `xa11y` on general user sessions without risking cross-process acquisition of sensitive or unverified control contents.

## 2. Narrow Generic Upstream API Proposal

This capability benefits **all** accessibility consumers (screen readers, UI invalidation watchers, low-overhead test harnesses, privacy-compliant automation), not only AllAloud. It is 100% backward-compatible with `xa11y 0.17.2` because both `SubscribeOptions` and `Event` are already `#[non_exhaustive]`.

### Core Contract (`xa11y-core`)

1. **`EventTargetPolicy`** (default `FullSnapshot`):
   - `FullSnapshot`: preserves exact 0.17.2 behavior.
   - `RedactSensitiveBeforeRead`: two-phase read. Backends inspect role/subrole/password/protected metadata first. If classified `TargetSensitivity::Protected` or `TargetSensitivity::Unknown`, backends **must not** call value, text, or selected-text getters on the target provider, omit `value` and raw value attributes, and attach `Event::source_meta`.
   - `MetadataOnly`: zero content acquisition in the event callback (`Event::target = None`). Delivers `kind`, `app_pid`, `app_name`, `sequence`, `timestamp`, and `Event::source_meta` (native window handle, backend element identity, role, pre-read sensitivity). Ideal for non-editable document invalidation (`structure_changed`, `name_changed`, `window_*`) and screen-reader authority revalidation.
2. **`TargetSensitivity`**: `Ordinary | Protected | Unknown` (default `Unknown`; `should_withhold_value()` is true for both `Protected` and `Unknown`).
3. **`EventSourceMeta`**:
   - `native_window_handle: Option<u64>` (Win32 `HWND` or macOS `CGWindowID`) — causal correlation with foreground/focused window identity.
   - `element_identity: Option<String>` (UIA runtime ID / `stable_id`, IA2 unique ID, or AX identity token) — detects same-window control changes and stale nodes without fetching text.
   - `role: Option<Role>` — pre-read role.
   - `sensitivity: TargetSensitivity` — pre-read protection state.
4. **Explicit capability honesty (`Provider::subscribe_with_policy`)**:
   - Default trait impl delegates `FullSnapshot` to `subscribe_kinds(...)`, and returns `Err(Error::Unsupported { feature: "event:target_policy=..." })` for `RedactSensitiveBeforeRead` and `MetadataOnly` until a backend actually implements pre-read gating. Never silently downgrades a privacy-preserving request to `FullSnapshot` (aligns with `xa11y` Tenet 1).
5. **Loss, Ordering & Disconnect Semantics (already grounded in 0.17.2)**:
   - Bounded ring buffer (`SubscribeOptions::buffer`), monotonic `Event::sequence`, `Subscription::dropped()`, and `RecvStatus::Disconnected` + `Subscription::source_error()` already exist and require no breaking change; `MetadataOnly` significantly reduces event callback latency and drop rate under bursty DOM/UI updates.

## 3. Platform Feasibility & Backend Implementation Sketch

| Backend | Pre-read classification before value/text fetch | `MetadataOnly` IPC cost | Notes |
| --- | --- | --- | --- |
| **Windows UIA** (`xa11y-windows/src/uia.rs`) | Split `IUIAutomationCacheRequest` into `METADATA_CACHE` (`ControlType`, `IsPassword`, `NativeWindowHandle`, `AutomationId`, `RuntimeId`, `ClassName` — **excluding** `UIA_ValueValuePropertyId`, `UIA_RangeValueValuePropertyId`, `UIA_ValuePatternId`) and optional Phase-2 value fetch only when `CachedIsPassword()` succeeds with `VARIANT_FALSE` and `ControlType` is recognized. | 1 small metadata `BuildUpdatedCache` (no Value/Text pattern calls). | Fixes silent `unwrap_or(FALSE)` degradation; failed `CachedIsPassword()` maps to `TargetSensitivity::Unknown`. |
| **Windows IA2** (`xa11y-windows/src/ia2/`) | Read `get_accState` + `ia2_states` + `get_accRole` first. If `STATE_SYSTEM_PROTECTED` (`0x2000_0000`), `IA2_STATE_PROTECTED`, or state read error, classify `Protected`/`Unknown` and skip `get_accValue` / `get_accDescription` / `IAccessibleText`. | Single role+state+uniqueID read, zero BSTR value/text fetches. | Eliminates `ia2/mod.rs:657–660` eager value read. |
| **macOS AX** (`xa11y-macos/src/ax.rs`) | Check `IsSecureEventInputEnabled()` first, then fetch a 4-attribute metadata batch (`AXRole`, `AXSubrole`, `AXIdentifier`, `AXWindow`) *without* `AXValue`. Only fetch full `BatchAttrs` (with `AXValue`) when `policy == RedactSensitiveBeforeRead` and `sensitivity == Ordinary`. Also filter `AXObserverAddNotification` registrations by requested `kinds`. | 1 tiny 4-attr Mach IPC (zero `AXValue` / `AXSelectedText` reads). | Removes `AXValue` from `raw` and `value` on secure/unknown elements; honors `SubscribeOptions::kinds` natively on macOS. |

## 4. Synthetic Reproducer & Verification Proof

To verify the `xa11y-core` contract without modifying AllAloud's locked registry dependencies, the exact patch below was applied to a disposable copy of published `xa11y-core 0.17.2` (`/tmp/xa11y-core-patched`), tested offline with `cargo test --offline --lib` and `cargo clippy --offline --lib -- -D warnings`, and then removed:

- **Result**: **512 passed, 0 failed, 0 Clippy warnings** (including `exhaustive_enums` and `exhaustive_structs` crate lints).
- **New instrumented test** (`event_provider::tests::target_policy_gates_sensitive_value_getter_before_acquisition`): constructs an `InstrumentedControl` with an `AtomicUsize` value-getter counter and verifies:
  - `TargetSensitivity::Protected`: `value_reads == 0` under both `MetadataOnly` and `RedactSensitiveBeforeRead`.
  - `TargetSensitivity::Unknown`: `value_reads == 0` under both `MetadataOnly` and `RedactSensitiveBeforeRead`.
  - `TargetSensitivity::Ordinary`: `value_reads == 0` under `MetadataOnly`, `value_reads == 1` under `RedactSensitiveBeforeRead`.
- **AllAloud-side instrumented proof**: see also `crates/okur-runtime/tests/native_qualification_lab.rs` (`lab_1_instrumented_provider_proves_sensitive_getter_is_never_called`), which enforces the same zero-read invariant in AllAloud's native adapter layer until upstream adopts this contract.

## 5. Verified Minimal Unified Diff (`xa11y-core 0.17.2`)

```diff
diff -ru xa11y-core-0.17.2/src/event.rs xa11y-core-patched/src/event.rs
--- xa11y-core-0.17.2/src/event.rs
+++ xa11y-core-patched/src/event.rs
@@ -320,8 +320,56 @@
     Fullscreen,
 }
 
+/// Sensitivity classification of an event target established **before**
+/// reading any value or text attributes from the target provider.
+///
+/// Backends classify sensitivity conservatively from metadata alone
+/// (`UIA_IsPasswordPropertyId`, MSAA `STATE_SYSTEM_PROTECTED` /
+/// `IA2_STATE_PROTECTED`, macOS `AXRole`/`AXSubrole == "AXSecureTextField"`
+/// and `IsSecureEventInputEnabled()`). When the backend cannot verify
+/// non-sensitivity (for example, a missing/failed property read or unknown
+/// custom control), it reports [`Self::Unknown`] rather than [`Self::Ordinary`].
+#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
+#[serde(rename_all = "snake_case")]
+#[non_exhaustive]
+pub enum TargetSensitivity {
+    /// Metadata explicitly verified the target is not a protected/password field.
+    Ordinary,
+    /// Target is a password, secure-input, or protected control.
+    Protected,
+    /// Sensitivity could not be verified from pre-read metadata; consumers
+    /// handling private input should treat this conservatively as protected.
+    #[default]
+    Unknown,
+}
+
+impl TargetSensitivity {
+    /// Whether callers must refrain from reading target text/value attributes.
+    pub const fn should_withhold_value(self) -> bool {
+        !matches!(self, Self::Ordinary)
+    }
+}
+
+/// Lightweight, value-free metadata attached to an [`Event`] when subscribed
+/// under [`crate::EventTargetPolicy::MetadataOnly`] or
+/// [`crate::EventTargetPolicy::RedactSensitiveBeforeRead`].
+#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
+#[non_exhaustive]
+pub struct EventSourceMeta {
+    /// Originating top-level or control native window handle when available
+    /// (Win32 HWND cast to `u64`, or macOS CGWindowID).
+    pub native_window_handle: Option<u64>,
+    /// Backend-stable element identity (UIA runtime ID / stable_id, IA2 unique
+    /// ID, or AX element identity token) for causal correlation and invalidation
+    /// without reading element text/value.
+    pub element_identity: Option<String>,
+    /// Normalized role established from pre-read metadata alone.
+    pub role: Option<crate::Role>,
+    /// Pre-read sensitivity classification.
+    pub sensitivity: TargetSensitivity,
+}
+
 reader_writer_pair! {
     /// An accessibility event delivered to subscribers.
@@ -375,6 +423,9 @@
         /// [`Subscription::dropped`](crate::Subscription::dropped)). A
         /// backend writes 0; the channel overwrites it.
         pub sequence: u64,
+        /// Optional pre-read metadata and sensitivity classification populated
+        /// without fetching value/text attributes.
+        pub source_meta: Option<EventSourceMeta>,
     }
 }
@@ -469,6 +520,7 @@
             text_change: None,
             announcement: None,
             sequence: 0,
+            source_meta: None,
         }
     }
diff -ru xa11y-core-0.17.2/src/event_provider.rs xa11y-core-patched/src/event_provider.rs
--- xa11y-core-0.17.2/src/event_provider.rs
+++ xa11y-core-patched/src/event_provider.rs
@@ -470,6 +470,33 @@
     }
 }
 
+/// Controls how much target data a backend reads from an accessibility
+/// provider before delivering an [`Event`].
+#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
+#[non_exhaustive]
+pub enum EventTargetPolicy {
+    /// Existing behavior: snapshot full [`crate::ElementData`] on each event.
+    #[default]
+    FullSnapshot,
+    /// Two-phase read: inspect role/subrole/password/protected metadata first.
+    /// If classified [`crate::TargetSensitivity::Protected`] or
+    /// [`crate::TargetSensitivity::Unknown`], never query value/text/selected-text
+    /// getters from the target provider; populate `Event::source_meta` and omit
+    /// `value` / raw value attributes from `Event::target`.
+    RedactSensitiveBeforeRead,
+    /// Never snapshot value, text, description, geometry, or children in the
+    /// event callback. Deliver only event kind, PID, sequence, timestamp, and
+    /// `Event::source_meta` with `Event::target = None`.
+    MetadataOnly,
+}
+
 #[derive(Debug, Clone, Default, PartialEq, Eq)]
 #[non_exhaustive]
 pub struct SubscribeOptions {
     pub kinds: Vec<String>,
     pub buffer: Option<usize>,
+    pub target_policy: EventTargetPolicy,
 }
 
 impl SubscribeOptions {
@@ -498,6 +527,12 @@
         self.buffer = Some(events);
         self
     }
+
+    /// Set the pre-read target acquisition policy.
+    pub fn target_policy(mut self, policy: EventTargetPolicy) -> Self {
+        self.target_policy = policy;
+        self
+    }
 }
@@ -565,7 +600,7 @@
-    let sub = provider.subscribe_kinds(element, kinds.as_deref())?;
+    let sub = provider.subscribe_with_policy(element, kinds.as_deref(), options.target_policy)?;
     sub.restrict(kinds, buffer);
     Ok(sub)
 }
diff -ru xa11y-core-0.17.2/src/provider.rs xa11y-core-patched/src/provider.rs
--- xa11y-core-0.17.2/src/provider.rs
+++ xa11y-core-patched/src/provider.rs
@@ -734,6 +734,30 @@
         self.subscribe(element)
     }
+
+    /// Subscribe with an explicit [`crate::EventTargetPolicy`].
+    ///
+    /// Backends that do not yet implement pre-read sensitivity or metadata-only
+    /// mode fail explicitly with [`Error::Unsupported`] rather than silently
+    /// downgrading to [`crate::EventTargetPolicy::FullSnapshot`].
+    fn subscribe_with_policy(
+        &self,
+        element: &ElementData,
+        kinds: Option<&[&str]>,
+        policy: crate::EventTargetPolicy,
+    ) -> Result<Subscription> {
+        match policy {
+            crate::EventTargetPolicy::FullSnapshot => self.subscribe_kinds(element, kinds),
+            crate::EventTargetPolicy::RedactSensitiveBeforeRead => Err(Error::Unsupported {
+                feature: "event:target_policy=redact_sensitive_before_read".into(),
+            }),
+            crate::EventTargetPolicy::MetadataOnly => Err(Error::Unsupported {
+                feature: "event:target_policy=metadata_only".into(),
+            }),
+        }
+    }
 }
```

## 6. Attribution & Upstream Submission Policy

- Based on MIT-licensed `xa11y` 0.17.2 (`https://github.com/xa11y/xa11y`).
- **Action required before submission**: Owner approval to open an upstream RFC/issue or PR on `xa11y/xa11y` (following the pattern of our merged PR `#791`). Until upstream lands and publishes a registry release supporting `EventTargetPolicy::{RedactSensitiveBeforeRead, MetadataOnly}`, AllAloud retains its native pre-read privacy adapters for focus/text/value acquisition and uses `xa11y 0.17.2` only for non-content window/document invalidation and approved read-only queries.
