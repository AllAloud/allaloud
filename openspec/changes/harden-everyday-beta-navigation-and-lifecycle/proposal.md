# Change: Harden Everyday Screen Reader Navigation, Lifecycle & Closed-Beta Preparation

## Why

Checkpoint `b7930267` (`qualify-everyday-screen-reader-beta`, hosted CI `52698565643` 7/7 green) established a working interactive screen-reader beta on macOS Apple Silicon and Windows x64/ARM64. Real native qualification on Chrome, Apple WebKit, and Microsoft Edge surfaced five high-impact everyday defects and closed-beta readiness gaps that must be hardened before inviting consenting blind and visually impaired testers:

1. **Browser Active-Document Selection Conflicts**:
   - On Windows (`uia_capture::page_document`), when Edge/Chromium opens a WebUI bubble, sidebar, popup, or split view alongside the active tab (`>1` visible `Chrome_RenderWidgetHostHWND`), fallback `FindFirst(TreeScope_Descendants, Document)` selects the first `Document` in UIA tree order (for example Edge's 13-node sync popup) instead of the focused/primary page document.
   - On macOS (`aar_find_web_area`), climbing from `AXFocusedUIElement` stops at an inner `<iframe>` `AXWebArea` instead of resolving the outermost top-level `AXWebArea` in the active window, and BFS from the focused window returns the first `AXWebArea` encountered rather than selecting the largest visible non-protected main document when DevTools, sidebars, or popups coexist.
2. **Whole-Tree Rebuilds Resetting Virtual Browse Position**:
   - `NativeReaderRuntime::handle_document_tree` currently reconstructs the entire `VirtualCursor` at offset `0` on every `doc_hash` mutation (dynamic DOM inserts, live-region updates, counter increments, dialog open/close), losing the user's reading position and triggering redundant full rebuilds when only a bounded subtree changed.
3. **Naive Live-Region Deduplication & Single-Level Modal Dialog Tracking**:
   - `handle_native_live_region` deduplicates solely by static `region_id -> text`, causing genuinely distinct causal events with identical text (e.g., clicking "Save" twice or repeated identical alerts) to be silently dropped while lacking explicit priority separation between `Assertive` interrupts and queued `Polite` updates.
   - `handle_web_dialog_state` tracks only a single `Option<String>`, failing to restore focus cleanly across nested modal dialogs (`Dialog A -> Dialog B -> close B -> Dialog A -> close A -> trigger control`).
4. **Windows UIA Object-Review Latency (~12.1 ms/step)**:
   - `WindowsObjectReviewAdapter::step` currently walks `ElementFromHandle(fg)` + `find_by_runtime_id` (`TreeScope_Subtree`) plus ~15 individual cross-process COM property calls on every keypress, measuring `12.1 ms` p50 on Windows 11 ARM64 vs `1.15 ms` on macOS.
5. **Closed-Beta Distribution, Tester Onboarding & Invitation Readiness**:
   - Testers need fresh verified `--release` portable packages (`AllAloud.app` ARM64 ZIP; Windows x64/ARM64 portable ZIPs with accessible README, exact SHA/version, `SHA256SUMS`, truthful signing status), honest verification of private download access (without making any public release), a screen-reader-friendly onboarding guide (plain text + accessible HTML + Markdown), and ready-to-review English, Hebrew, and Russian invitation emails.

## What Changes

- **Shared Runtime Hardening (`crates/okur-runtime`)**:
  - Add `document_sync` (`DocumentIdentity`, `CursorAnchor`, `DocumentSyncOutcome`, `DocumentSyncMetrics`, `ModalDialogStack`, `LiveRegionCausality`, bounded subtree patching with safe full-rebuild fallback, and navigation position restoration when valid).
  - Upgrade `NativeReaderRuntime`:
    - Stable `DocumentIdentity` tracking + `handle_document_tree_sync` and `handle_document_subtree_patch` (bounded incremental patch into cached AOM tree, preserving virtual cursor position across same-document mutations and cleanly resetting/invalidating on tab switch, URL navigation, reload, window switch, or protected transitions).
    - Causal live-region deduplication (`handle_native_live_region_causal` + backward-compatible `handle_native_live_region`): unchanged snapshot re-scans deduplicate, same-burst redundant OS re-fires deduplicate, while equal text from genuinely distinct causal events (new user action / causal token / cleared-then-restored text) is never dropped; strict priority ordering (`Assertive` preempts/interrupts, `Polite` queues without clobbering active focus speech).
    - Nested modal focus restoration (`ModalDialogStack`, depth-capped at 8) saving and restoring return anchors across nested dialogs and gracefully clamping when a trigger element was dynamically removed.
- **macOS Active Document & Hardening (`crates/okur-macos`, `crates/okur-macos-ui`)**:
  - Harden `aar_find_web_area` to climb to the outermost non-protected `AXWebArea` inside the active window when focus is inside frames/iframes, and when focus is outside web content to score visible non-protected `AXWebArea` candidates in the focused window by bounding area (`AXSize`) so popups/sidebars/DevTools never hijack the active page.
  - Wire stable document identity, causal live-region signals, nested modal stacks, and incremental/anchor-preserving sync into `MacLiveRuntimeControl` and `macos-lab`.
- **Windows Active Document & Epoch-Bound UIA Review Cache (`crates/okur-windows`, `crates/okur`)**:
  - Harden `uia_capture::page_document` to prefer the focused element's outermost non-protected `Document` inside the foreground window, and when multiple visible `Chrome_RenderWidgetHostHWND` / `Document` surfaces exist, select the largest visible non-protected web viewport belonging to the foreground PID so Edge/Chromium popups and sidebars never hijack page capture.
  - Optimize `WindowsObjectReviewAdapter` with an epoch-bound UIA element cache (`(app_pid, launch_epoch_ms, fg_hwnd_raw, runtime_id, cached_at)`) plus single-element `BuildUpdatedCache` (`TreeScope_Element`) AFTER pre-read `IsPassword` + `ES_PASSWORD` validation — targeting ~`1–2 ms` per review step while preserving **zero** additional `IUIAutomation` lines (`uia_outside_xa11y == 249`, `uia_relocated_bridge == 24`) and strict stale-handle invalidation.
  - Wire stable document identity, causal live-region signals, nested modal stacks, and anchor-preserving sync into `WindowsLiveRuntimeControl`.
- **Extended Deterministic Fixtures, Native Labs & Benchmarks**:
  - Extend `tests/fixtures/web-interactive-beta-fixture.html` with large dynamic DOM list generation/mutation, nested modal dialog (`Dialog 1 -> Nested Confirm Dialog 2`), distinct-event repeated live-region trigger, embedded `<iframe>`, and floating popup conflict controls.
  - Add durable regression tests and native macOS + Windows 11 ARM64 VM qualification covering large dynamic trees, rapid tab switching, browser popup conflicts, secure input, stale actions, permission loss, speech recovery, keyboard fail-open, Emergency Stop, and comparable `--release` before/after benchmarks.
- **Closed-Beta Distribution, Onboarding Guide & Invitation Drafts**:
  - Build and verify fresh `--release` packages from the final accepted commit (macOS ARM64 `AllAloud.app` ZIP, Windows x64 & ARM64 portable ZIPs), audit private distribution link access truthfully without publishing a public release, and deliver screen-reader-friendly onboarding guides (`.txt`, `.html`, `.md`) plus ready-to-review English, Hebrew, and Russian invitation email drafts.

## Impact

- Affected crates: `okur-runtime`, `okur-macos`, `okur-macos-ui`, `okur-windows`, `okur`, plus `tests/fixtures/`, `tests/packaging/`, and `docs/allaloud/`.
- Preserves unmodified crates.io `xa11y* = 0.17.2` across all 12 target/feature combinations (ADR 001), pending upstream PR #799 without depending on it, exact `.agents/structure-baseline.json` ratchets (`uia_outside_xa11y == 249`, `uia_relocated_bridge == 24`, `platform_cfg_sites == 1`, `neutral_platform_cfg == 0`), Linux X11 qualification, strict Off-by-default launch, fail-open keyboard safety, pre-read privacy, and non-publication boundaries.
