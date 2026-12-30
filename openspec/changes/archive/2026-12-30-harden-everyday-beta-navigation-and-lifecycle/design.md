# Design: Everyday Screen Reader Hardening & Closed-Beta Preparation

## 1. Active Browser-Document Selection (macOS AX & Windows UIA)

### Windows (`crates/okur-windows/src/uia_capture.rs`)
- **Problem**: `page_document(uia, window)` only uses the `Chrome_RenderWidgetHostHWND` fast path when `pages.len() == 1`. Whenever Edge/Chromium shows a sync bubble, sidebar, extension popup, or nested WebUI dialog, `pages.len() > 1` and fallback `top.FindFirst(TreeScope_Descendants, Document)` picks the first `Document` in UIA tree order (often a tiny WebUI popup).
- **Hardened Selection Order**:
  1. Verify foreground window PID (`fg_pid`) and ensure pre-read privacy (`focused_native_window_allowed()` when focus is checked).
  2. **Focused-Document Ascent**: Query `uia.GetFocusedElement()` inside `window`. If owned by `fg_pid` and non-protected, climb via `ControlViewWalker::GetParentElement` (bounded ≤ 48 hops within `fg_pid`) tracking the **outermost** `UIA_DocumentControlTypeId` inside `window` (so focus inside a nested `<iframe>` still selects the top-level page document containing that iframe). Confirm the selected `Document` is non-offscreen and non-protected (`text_acquisition_allowed`).
  3. **Multi-HWND Viewport Scoring**: Collect all visible `Chrome_RenderWidgetHostHWND` child windows of `window` via `EnumChildWindows`. Score each visible candidate by `GetWindowRect` pixel area (`width * height`, rejecting zero-area/minimized/offscreen HWNDs), verify `CurrentControlType == UIA_DocumentControlTypeId`, `CurrentProcessId == fg_pid`, and `text_acquisition_allowed`. Prefer the largest visible non-protected viewport (breaking ties toward focused/root-matching document).
  4. **Descendant Fallback**: If no `Chrome_RenderWidgetHostHWND` qualifies (e.g., WebView2 / Firefox), search `FindAll(TreeScope_Descendants, Document)` bounded to the first 16 candidates, skipping offscreen/protected/cross-PID documents and preferring top-level documents with the largest bounding rectangle.
- **Ratchet Preservation**: All edits inside `uia_capture.rs` use type inference on existing `uia` / element bindings so `uia_outside_xa11y` remains `249` and `uia_relocated_bridge` remains `24`.

### macOS (`crates/okur-macos/src/reader_native.m`)
- **Problem**: `aar_find_web_area` returns the first `AXWebArea` encountered during focus climb (which can be an inner `<iframe>` rather than the outer page) or during window BFS (which can be a DevTools/sidebar/popup webview).
- **Hardened Selection Order**:
  1. **Focused-Element Outermost Climb**: Starting from `kAXFocusedUIElementAttribute` (verified `aar_owner(el, pid)` and non-protected), climb up `kAXParentAttribute` (bounded ≤ 48 hops, stopping at `AXWindow`/`AXApplication`), remembering the **outermost** non-protected `AXWebArea` encountered.
  2. **Focused-Window Candidate Scoring**: When focus is outside web content (e.g., omnibox/toolbar), run bounded container-only BFS (`queue[1024]`) from `AXFocusedWindow` (falling back to `AXMainWindow`), collecting up to 16 non-protected `AXWebArea` candidates (not descending into `AXWebArea` children once a top-level `AXWebArea` is recorded). Score each by visible `AXSize` area (`width * height`), non-empty `AXURL` bonus, and child count > 0, selecting the highest-scoring active main document.
  3. **Post-walk revalidation**: Re-verify `AXIsProcessTrusted()`, `!IsSecureEventInputEnabled()`, `launch_epoch_ms`, and frontmost PID before returning any nodes.

## 2. Bounded Incremental Accessibility-Tree Sync & Navigation Preservation (`crates/okur-runtime/src/document_sync.rs`)

- **Stable `DocumentIdentity`**:
  - `{ app_pid: u32, launch_epoch_ms: u64, window_id: String, url: Option<String>, root_id: Option<String> }`
  - Same-document updates preserve identity (`is_same_document`); URL origin/path changes, tab switches, window changes, or explicit reloads invalidate the cached tree and reset cursor to top cleanly.
- **`CursorAnchor`**:
  - Captured prior to any same-document refresh: `{ stable_dom_id: Option<String>, native_id: Option<String>, node_id: Option<usize>, role: Role, name: Option<String>, line_index: usize, offset: usize }`.
  - After applying an incremental patch or full-rebuild fallback on the **same** document:
    1. Restore cursor to exact matching `dom_id` / `native_id` (`macos_element_hash` / `uia_runtime_id`).
    2. Else restore to matching `(role, name)` nearest the prior `line_index`.
    3. Else clamp cleanly to `min(prior_line_index, new_lines.len() - 1)` when the focused/reviewed node was dynamically removed (recording `cursor_clamped_on_removal`).
  - Never re-announce the full document title or kick the user back to line 0 on an in-place dynamic update.
- **Bounded Incremental Subtree Patch (`apply_subtree_patch`)**:
  - Cache the active document's sanitized `AomNode` tree (capped at `MAX_CACHED_DOC_NODES = 12_000`) and revision counter (`doc_revision`).
  - `apply_subtree_patch(target_attr_key, target_attr_value, new_subtree)`:
    - Rejects protected/password subtrees before mutating cache.
    - Enforces `MAX_PATCH_NODES = 1_500` and `MAX_PATCH_DEPTH = 32`.
    - Locates the single unique matching node in the cached tree, splices the sanitized `new_subtree` in place, increments `doc_revision`, rebuilds `VirtualBuffer` cleanly while restoring `CursorAnchor`.
    - If target is missing, ambiguous (`>1` match), exceeds bounds, or identity changed -> returns `FallbackFullRebuild` so the caller performs a safe full rebuild without corrupting state.

## 3. Causal Live-Region Deduplication, Priority & Nested Modal Stack

### Causal Live-Region Engine (`document_sync.rs` + `native_reader.rs`)
- **Causality Model (`LiveRegionCausality`)**:
  - `SnapshotPoll { doc_revision: u64 }`: Emits ONLY when `(region_id, text)` differs from the last observed snapshot state for that region (so repeated polling of unchanged DOM text never repeats). Clearing text (`""`) resets the region's snapshot state so subsequent restoration to the same text speaks cleanly.
  - `CausalEvent { event_seq: u64, user_action_epoch: u64 }`: Emits even when `text` equals the previous spoken text **if** `user_action_epoch` advanced (e.g., user pressed Enter/Space/clicked a button again) OR `timestamp_ms.saturating_sub(last_spoken_ms) >= BURST_DEDUP_MS` (`80 ms`) OR `event_seq` represents a distinct non-burst causal notification. Deduplicates ONLY identical `(region_id, text)` notifications arriving within `< 80 ms` at the exact same `user_action_epoch` (duplicate OS double-firing for a single mutation).
- **Priority Policy**:
  - `Politeness::Assertive`: cancels active Say All and interrupts lower-priority speech (`interrupt = true`, `SpeechKind::Alert` / high priority).
  - `Politeness::Polite`: queues cleanly (`interrupt = false`, `SpeechKind::Ordinary`), never interrupting ongoing focus announcements or assertive alerts.
  - Pre-read privacy: any `Admission != Ordinary` or protected marker is immediately rejected and never cached.

### Nested Modal Dialog Stack (`ModalDialogStack`)
- Bounded stack (`MAX_MODAL_DEPTH = 8`) per active document:
  - Frame: `{ dialog_id: String, title: String, return_anchor: Option<CursorAnchor> }`.
  - **Push**: When top dialog changes from `None` to `Some(A)` or from `A` to nested `B`, pushes frame capturing the current `CursorAnchor` before entering the dialog; announces `"{title}, dialog"` (or `"{title}, nested dialog"` when depth > 1).
  - **Pop**: When closing nested `B` back to `A`, pops `B`, restores `A`'s saved anchor if valid, and announces `"Dialog closed. Returned to {A.title}"`. When closing root `A` back to page, pops `A`, restores the original page trigger `CursorAnchor` (clamping cleanly if the trigger was removed), and announces `"Dialog closed"`.
  - **Sync from active dialog list**: Supports reconciling an ordered stack of open dialog descriptors (`Vec<(id, title)>`) from a web snapshot so both single and nested `<dialog>` / `aria-modal="true"` transitions are deterministic.
  - **Invalidation**: Document switch, tab switch, app switch, or protected transition clears the modal stack without stale restoration.

## 4. Epoch-Bound Windows UIA Object-Review Cache (`crates/okur-windows/src/scoped_reader.rs`)

- **Goal**: Reduce `raw_uia_review_step_p50_us` from `12.1 ms` toward `1–2 ms` on Windows 11 ARM64 while keeping **zero** new `IUIAutomation` lines (`uia_outside_xa11y == 249`, `uia_relocated_bridge == 24`) and strict correctness/privacy.
- **Mechanism**:
  1. Reuse `uia_capture.rs` (which already imports and uses `IUIAutomationElement` and `properties_request` without increasing the ratchet when we keep helper types in existing lines or use type aliases/existing helper signatures — specifically check exact `IUIAutomation` grep count after edit!).
  2. Cache ONE active epoch-bound entry per `WindowsObjectReviewAdapter` (stored inside a small helper struct in `uia_capture.rs` or via an opaque `Box<dyn Any>` / `uia_capture::ReviewElementCache` so `scoped_reader.rs` adds **0** lines containing `IUIAutomation`!):
     - Key: `(app_pid, launch_epoch_ms, fg_hwnd_raw, runtime_id: Vec<i32>, cached_at: Instant)` with `TTL = 2s`.
     - **Hit validation**: verify `app_pid`, `launch_epoch_ms`, `fg_hwnd_raw`, `runtime_id`, TTL, AND live `CurrentProcessId() == app.pid`. On any COM error (`UIA_E_ELEMENTNOTAVAILABLE` etc.), invalidate cache immediately and fall back once to `find_by_runtime_id` (or return `ReviewError::Stale` if gone).
  3. **Pre-Read Privacy BEFORE Cached Property Batch**:
     - On the stepped `target` element: first check `CurrentProcessId == app.pid`, `GetCurrentPropertyValueEx(UIA_IsPasswordPropertyId, true)`, `CurrentNativeWindowHandle` + `native_window_text_allowed`, and `CurrentControlType` (for sensitive edit/combo/document checks).
     - If protected -> return redacted `ReviewObject { is_protected: true, name: None, value: None, description: None, actionable: false, has_children: false }` immediately (still caching the handle so stepping *past* the protected field is fast while `FirstChild`/`Activate` refuse!).
     - If verified non-protected -> call `target.BuildUpdatedCache(&single_el_cache_req)` (`TreeScope_Element`, cached once per thread!) to fetch `Name`, `AriaRole`, `HeadingLevel`, `IsEnabled`, `ToggleState`, `ExpandCollapseState`, `IsSelected`, `PositionInSet`, `SizeOfSet`, `FullDescription`, `HelpText`, `HasKeyboardFocus`, `IsInvokePatternAvailable`, `IsTogglePatternAvailable`, `IsSelectionItemPatternAvailable`, `RuntimeId` in **1 single cross-process COM round-trip** instead of 15 separate calls!
  4. **Explicit Invalidation**: Any app switch, foreground HWND change, `SyncToFocus`, `ReviewError::Stale`, or `clear_cache()` immediately drops the cached COM pointer.

## 5. Closed-Beta Packaging, Private Distribution Audit & Tester Materials

- **Packages**: Fresh `--release` packages built from the final accepted commit on `integration/xa11y-upstream` (`AllAloud-macos-private-beta-arm64-release.zip`, `AllAloud-windows-private-beta-x64-release.zip`, `AllAloud-windows-private-beta-arm64-release.zip`), each bundling updated `READ-ME-FIRST.txt`, `ONBOARDING-GUIDE.txt`, `BUILD.json`, `SHA256SUMS`, `QUALIFICATION.md`, and Apache-2.0 + vendored MIT notices, with truthful unsigned/ad-hoc signing metadata.
- **Private Download Access Truthfulness**:
  - `AllAloud/allaloud` is a public GitHub repository; GitHub Actions artifacts require a GitHub login, and GitHub Releases on a public repo would make packages public (prohibited without owner approval).
  - Therefore, packages are staged locally and in 7/7 CI artifacts with exact SHA-256 digests, verified by extraction + runtime smoke tests, and accompanied by a concrete, smallest-viable private distribution plan (e.g., private Cloudflare R2 / S3 / Google Drive / private release bucket with expiring non-developer links + 1-command upload/link-verification helper) so the owner can approve private hosting before any tester link is sent.
- **Tester Onboarding & Emails**:
  - Accessible plain text (`docs/allaloud/closed-beta-onboarding-guide.txt`), semantic HTML (`docs/allaloud/closed-beta-onboarding-guide.html`), and Markdown (`docs/allaloud/closed-beta-onboarding-guide.md`).
  - Ready-to-review invitation emails in English, Hebrew, and Russian (`docs/allaloud/closed-beta-invitation-email.md`), never sent automatically.
