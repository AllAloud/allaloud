# Upstream `xa11y` Navigation & Privacy Contribution Candidates

- Date: 2026-12-30
- Branch: `integration/xa11y-upstream`
- Pinned Registry Baseline: unmodified crates.io `xa11y* = 0.17.2` (verified across all 12 target/feature combinations by `.agents/scripts/check-xa11y-registry.py`)
- Pending Upstream PR Preserved: `xa11y` PR #799 (not assumed merged; no unpublished dependency introduced)
- Policy: Follow [ADR 001](../../openspec/adr/001-xa11y-upstream-first.md) — no unnecessary forks, no unsolicited external PRs; keep application policy, speech, navigation cursors, and UX inside AllAloud while documenting genuinely generic accessibility-layer gaps for independent upstream contribution.

## Summary of Architecture Disposition

During the `qualify-everyday-screen-reader-beta` milestone, AllAloud built a shared platform-independent `ObjectReviewCursor` (`crates/allaloud-runtime/src/object_review.rs`), live Safari/Chromium (`AXWebArea`) and Microsoft Edge (UIA) web browsing, ARIA live-region routing, and event-driven runtime loops.

Every new native capability was implemented cleanly through thin, pre-read-private adapters (`MacObjectReviewAdapter`, `WindowsObjectReviewAdapter`, `WindowsWinEventMetadataSubscriptions`) **without** forking `xa11y`, adding unpublished dependencies, or adding a single new `IUIAutomation` call site outside `uia_bridge.rs` (`uia_outside_xa11y == 249`, `uia_relocated_bridge == 24`).

Audit of `xa11y 0.17.2` identified **four concrete, generic accessibility-layer gaps** useful to any screen reader, assistive tool, or accessibility inspector built on `xa11y`.

---

## Candidate 1: `EventTargetPolicy::MetadataOnly` (Pre-Read-Private Event Subscriptions)

- **Observed Gap (`xa11y-windows 0.17.2`, `xa11y-macos 0.17.2`)**:
  - In `xa11y-windows-0.17.2/src/uia.rs` (`App::subscribe_with`), subscriptions attach to the desktop root with `BATCH_PROPERTIES` (which includes `UIA_ValueValuePropertyId`, `Name`, `FullDescription`, `HelpText`) and call `snapshot_or_log(el)` inside the callback *before* the caller can inspect whether the target element is a password field, secure desktop, or out-of-scope process.
  - Because content is already fetched across IPC before callback delivery, post-read redaction is insufficient for strict pre-read privacy.
- **AllAloud Adapter Today**:
  - Windows uses `WindowsWinEventMetadataSubscriptions` (kernel-PID-scoped `SetWinEventHook` covering `0x0003..=0x0007` and `0x8000..=0x8019` including `EVENT_OBJECT_LIVEREGIONCHANGED`), delivering integer metadata (`event_id`, `hwnd`, `id_object`, `id_child`) with zero COM/UIA/text reads in the hook callback.
  - macOS uses `ScopedAxObserver` (per-PID `AXObserver` notifying only event-kind enums and timestamps).
- **Proposed Generic Upstream API**:
  ```rust
  pub enum EventSnapshotPolicy {
      /// Existing default behavior: fetch full property batch on event.
      FullSnapshot,
      /// Deliver only process/window/element handle identity and event kind;
      /// never read Value, Name, Description, or Text inside the callback.
      MetadataOnly,
  }
  ```
- **Minimal Reproducer**:
  1. Subscribe to `window_opened` / `focus_changed` on a process containing an `ES_PASSWORD` / `AXSecureTextField` control populated with canary text.
  2. Focus the password field.
  3. Under `FullSnapshot`, `Value`/`Name` IPC calls fire before the consumer runs; under `MetadataOnly`, zero content-bearing property queries execute before the consumer classifies protection.
- **Why Generic**: Essential for any privacy-respecting screen reader, compliance auditor, or enterprise automation agent.

---

## Candidate 2: Single-Step Bounded Tree Navigation (`Element::parent`, `first_child`, `next_sibling`, `previous_sibling`)

- **Observed Gap (`xa11y 0.17.2`)**:
  - `xa11y` excels at whole-window snapshots (`tree()`, `find()`), which walk entire subtrees.
  - Everyday screen-reader object review (`Parent`, `FirstChild`, `NextSibling`, `PrevSibling`, `NextObject`, `PrevObject`) requires **O(1) single-step navigation** relative to a cached native handle without re-walking thousands of nodes on every keypress, plus a pre-read protection predicate *before* populating `name`/`value`/`description` on the stepped node.
- **AllAloud Adapter Today**:
  - `MacObjectReviewAdapter` (`aa_macos_review_step` in `reader_native.m`) caches one bounded `AXUIElementRef`, queries `kAXParentAttribute` / `kAXChildrenAttribute` directly (bounded to 512 children), checks `aar_element_is_protected` first, and returns a single `ReviewObject`.
  - `WindowsObjectReviewAdapter` (`scoped_reader.rs`) uses `ControlViewWalker` (`GetParentElement`, `GetFirstChildElement`, `GetLastChildElement`, `GetNextSiblingElement`, `GetPreviousSiblingElement`), validates `CurrentProcessId == app.pid`, checks `UIA_IsPasswordPropertyId` + `ES_PASSWORD` first, and returns a single `ReviewObject`.
- **Proposed Generic Upstream API**:
  ```rust
  pub trait ElementNavigator {
      fn parent(&self) -> Result<Option<ElementHandle>, Error>;
      fn first_child(&self) -> Result<Option<ElementHandle>, Error>;
      fn last_child(&self) -> Result<Option<ElementHandle>, Error>;
      fn next_sibling(&self) -> Result<Option<ElementHandle>, Error>;
      fn previous_sibling(&self) -> Result<Option<ElementHandle>, Error>;
      fn is_protected_before_read(&self) -> Result<bool, Error>;
  }
  ```
- **Minimal Reproducer**:
  1. Attach to a 2,500-node accessibility tree (or browser document).
  2. Measure latency of `parent()` / `next_sibling()` vs full subtree snapshot (and cached single-element `BuildUpdatedCache` vs uncached `find_by_runtime_id`).
  3. On Windows 11 ARM64 (`--release`), uncached tree-search + per-property COM queries took `12.11 ms` p50 (`15.00 ms` p95), whereas epoch-bound single-handle caching + two-phase content-free privacy/metadata `BuildUpdatedCache` dropped latency to **`1.76–1.99 ms` p50 (`3.53 ms` p95) — a 6.1–6.9× speedup** with zero pre-read privacy compromises; on macOS Apple Silicon (`--release`), cached single-step AX review measures **`0.97 ms` p50 (`1.20 ms` p95)**.
- **Why Generic**: Needed by screen-reader review cursors, accessibility tree inspectors (Accessibility Insights / Accessibility Inspector equivalents), and incremental focus explorers.

---

## Candidate 5: Active Main Browser Document Disambiguation (`App::active_web_document`)

- **Observed Gap (`xa11y-windows 0.17.2`, `xa11y-macos 0.17.2`)**:
  - Modern Chromium/Edge and WebKit/Safari windows frequently expose multiple simultaneous `Document` / `AXWebArea` elements in the same top-level window (e.g., Edge First-Run/Sync WebUI bubbles, DevTools panes, sidebar webviews, extension popups, and embedded `<iframe>` documents).
  - Naive `FindFirst(Document)` or first-match BFS frequently returns a small popup bubble or inner `<iframe>` instead of the active main page document.
- **AllAloud Adapter Today**:
  - Both macOS (`aar_find_web_area`) and Windows (`uia_capture::page_document`) first climb from the focused element (within the active window/PID) to the **outermost** non-protected `AXWebArea`/`Document`, and when focus is outside web content, score visible non-protected web viewport candidates by bounding area descending.
- **Minimal Reproducer**:
  1. Launch Microsoft Edge with a fresh profile displaying a sync WebUI bubble alongside a loaded page.
  2. Naive `FindFirst(Document)` returns the 13-node sync popup; focused-climb + largest-visible-viewport scoring deterministically selects the primary page document (`117+` nodes) while never crossing PID or protected boundaries.
- **Why Generic**: Every browser-aware assistive tool or test harness built on `xa11y` hits multi-`Document` Chromium/Edge and WebKit windows.

---

## Candidate 3: Chromium / Electron `AXManualAccessibility` Opt-In Helper (macOS)

- **Observed Gap (`xa11y-macos 0.17.2`)**:
  - On macOS, Chromium-based browsers (Google Chrome, Microsoft Edge, Brave, Arc) and Electron apps do **not** expose their `AXWebArea` accessibility tree until an assistive client sets `AXManualAccessibility = true` (and/or `AXEnhancedUserInterface = true`) on the target application's `AXUIElement`.
  - Without this opt-in, `AXWebArea` queries return empty trees on Chrome/Edge even when macOS Accessibility permission is granted.
- **AllAloud Adapter Today**:
  - `aa_macos_enable_browser_ax(pid)` in `crates/allaloud-macos/src/reader_native.m` sets `AXManualAccessibility = kCFBooleanTrue` (with a 100 ms messaging timeout) once per browser `app_epoch`.
- **Proposed Generic Upstream API**:
  ```rust
  impl App {
      /// Request manual/enhanced accessibility tree exposure on macOS apps
      /// (Chromium, Electron, WebKit) with a bounded IPC timeout.
      pub fn enable_manual_accessibility(&self) -> Result<(), Error>;
  }
  ```
- **Minimal Reproducer**:
  1. Launch Google Chrome on macOS with a local HTML file containing `<h1>` and `<button>`.
  2. Query `AXFocusedUIElement` / `AXChildren` without setting `AXManualAccessibility`: no `AXWebArea` content appears.
  3. Set `AXManualAccessibility = true` on `AXUIElementCreateApplication(pid)`: full `AXWebArea` hierarchy immediately appears.
- **Why Generic**: Affects every macOS accessibility consumer targeting Chrome, Edge, VS Code, Slack, or any Electron app.

---

## Candidate 4: ARIA Live-Region & Modal Dialog Properties in Cross-Platform Snapshot Model

- **Observed Gap (`xa11y 0.17.2`)**:
  - Modern web apps rely on `aria-live` (`polite` / `assertive`), `aria-modal` / `IsDialog`, and native live-region notifications (`AXLiveRegionChanged` on macOS, `EVENT_OBJECT_LIVEREGIONCHANGED = 0x8019` + `UIA_LiveSettingPropertyId` on Windows, `object:text-changed` / `live` object attribute on AT-SPI).
  - Exposing `live_politeness: Option<LivePoliteness>` and `is_modal: bool` directly on `xa11y`'s cross-platform node metadata (alongside `AXLiveRegionChanged` / `EVENT_OBJECT_LIVEREGIONCHANGED` metadata events) avoids platform-specific raw attribute lookups in every consumer.
- **AllAloud Adapter Today**:
  - macOS reads `AXARIALive`, `AXModal`, `AXDOMIdentifier`, and `AXURL` in `reader_native.m` and registers `AXLiveRegionChanged` / `AXLoadComplete` / `AXLayoutChanged`.
  - Windows captures `UIA_LiveSettingPropertyId` and `UIA_IsDialogPropertyId` in `uia_capture.rs` and listens to `0x8019` in `WindowsWinEventMetadataSubscriptions`.
- **Why Generic**: Standard ARIA 1.2 semantics required across macOS, Windows, and Linux accessibility clients.

---

## Non-Goals (Kept Inside AllAloud)

The following remain strictly inside AllAloud (`allaloud-core` / `allaloud-runtime` / platform UI crates) and should **not** be pushed upstream to `xa11y`:
- `ObjectReviewCursor` navigation policy, speech phrasing, and Say All cursor management.
- `TapAuthority` / `target_gate` fail-open keyboard safety and modifier chord maps.
- Browse mode vs. Forms mode transitions, quick-navigation key bindings, and live-region deduplication/priority queues.
- Control Center settings, voice catalogs, multilingual routing, and isolated profile storage.
