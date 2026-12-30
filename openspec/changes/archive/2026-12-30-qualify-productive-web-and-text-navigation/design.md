# Design: Productive Everyday Web & Text Navigation and Closed-Beta Hardening

## Architecture Overview

All new everyday web and text capabilities live in shared, platform-neutral Rust (`allaloud-core` and `allaloud-runtime`) with thin native UI/AX/UIA adapters on macOS and Windows. Zero logic is duplicated between operating systems, zero new crates.io dependencies are required, and all crates remain on unmodified registry `xa11y* = 0.17.2` per ADR 001.

### 1. Semantic Table Model (`allaloud-core`, `allaloud-windows-model`, `allaloud-macos`)

- **Attribute contract on `AomNode`**:
  - Table node (`Role::Table`): optional `aria_rowcount` / `row_count`, `aria_colcount` / `col_count`, `aria_role="grid"`, `caption` or `name`.
  - Row node (`Role::TableRow`): optional `aria_rowindex` / `row_index`.
  - Cell node (`Role::TableCell`): optional `tag="th"`, `scope="col"|"row"`, `rowspan` / `aria_rowspan`, `colspan` / `aria_colspan`, `aria_rowindex` / `row_index`, `aria_colindex` / `col_index`.
- **Platform plumbing (zero new UIA COM calls)**:
  - Windows (`crates/allaloud-windows-model/src/uia_snapshot.rs`): `UiaNode` already reads `grid_row`, `grid_column`, `grid_row_span`, `grid_column_span`, `grid_row_count`, `grid_column_count`, and `aria_properties` (`rowindex`, `colindex`, `rowcount`, `colcount`, `rowspan`, `colspan`). Copy these attributes into `AomNode.attributes` during `to_aom()` without adding a single `IUIAutomation` call site (preserving `uia_outside_xa11y == 249`).
  - macOS (`crates/allaloud-macos/src/reader_native.m` + `web_tree.rs`): extend `AAWebNode` / `RawWebNode` to read bounded AX table metadata (`AXRowIndexRange`, `AXColumnIndexRange`, `AXRowCount`, `AXColumnCount`, `AXARIARowIndex`, `AXARIAColIndex`, `AXARIARowCount`, `AXARIAColCount`) only for table/row/cell/header roles (zero extra calls for non-table nodes), and map `AXColumnHeader` -> `tag="th", scope="col"` and `AXRowHeader` -> `tag="th", scope="row"`.
- **Span-aware 2D occupancy grid (`crates/allaloud-core/src/linearize.rs` & `cursor.rs`)**:
  - Collect direct `TableRow` children AND rows inside transparent row-group containers (`thead`/`tbody`/`tfoot`/`rowgroup` groups) WITHOUT descending into nested `Role::Table` subtrees so outer tables never swallow inner table rows.
  - Build a ragged-safe 2D slot matrix `Vec<Vec<Option<TableCellInfo>>>` (or populate occupied span slots cleanly with `row_span`/`col_span` and exact `origin_row`/`origin_col`) while keeping `TableCellInfo` backward-compatible for all existing corpus parity tests (`12,818/13,414` JAWS parity untouched!).
  - Track optional `virtual_rows` / `virtual_cols` (declared ARIA total counts) and per-cell `aria_row` / `aria_col` (virtualized 1-based indices). When moving or reading a cell:
    - Report real `aria_row`/`aria_col` and `virtual_rows`/`virtual_cols` if present; never fabricate coordinates when grid structure is missing (`has_coordinates == false` -> honest unavailable message).
    - Speak `"blank"` (via Fluent catalog) for empty cells together with header and coordinates rather than emitting silence.
    - Select the **innermost** table containing `self.offset` in `resolve_table_pos()` (`min_by_key(|t| t.end_offset.saturating_sub(t.start_offset))`) so nested tables navigate cleanly independently of outer tables.
    - On jagged/irregular rows, moving vertically scans for the cell at column `c_idx` (or reports `"empty cell"` / boundary honestly without panicking or losing position).

### 2. Shared Elements List & Virtual Find Controllers (`crates/allaloud-runtime/src/web_dialogs.rs`)

Both dialogs reuse `allaloud_ui_model::{DialogSpec, Control, ControlKind, ToUi, FromUi, Value}` so the exact same controller drives macOS AppKit and Windows Win32 `#32770`:

- **Document & Epoch Safety Envelope**:
  - Each open tool dialog captures `(app: AppIdentity, app_epoch: u64, doc_identity: DocumentIdentity, doc_revision: u64, modal_root: Option<usize>, prior_offset: usize, prior_node_id: Option<usize>)`.
  - Before jumping or activating, the runtime re-verifies active app attachment, `app_epoch`, `DocumentIdentity`, and modal scope. If the user switched tabs, apps, or closed a modal while the dialog was open, the jump is refused cleanly (`"Document changed; action cancelled."`).
  - If the same document mutated (`doc_revision` changed while `DocumentIdentity` matches), the saved item anchor (`dom_id` / `runtime_id` / `macos_element_hash` / exact `(role, label, occurrence_index)`) is re-resolved against the updated `VirtualBuffer`; if removed or ambiguous, the runtime refuses to jump arbitrarily and announces `"Element is no longer available."`.
- **Elements List (`ElementsListController`)**:
  - Categories (`ElementCategory`): `Headings`, `Links`, `Landmarks`, `FormControls`, `Buttons`, `Tables`.
  - Builds sanitized items strictly from non-protected, modal-scoped nodes of the active `VirtualBuffer`. Protected/password fields expose only a redacted generic role label (`"Password edit"` / localized equivalent) — NEVER their name, value, or text.
  - Controls: Category dropdown (`category`), Filter search box (`filter`), Result count status (`count`), Accessible list (`items`, `ControlKind::ListBox`), `Jump` default button (`jump`), `Activate` button (`activate` — disabled for non-interactive categories like Headings/Landmarks/Tables), `Cancel` button (`cancel`).
  - Arrow navigation updates selected index and announces item + position; typing in `filter` filters in-memory immediately (zero AX/UIA calls) using Unicode case-insensitive & bidi-mark-tolerant matching and updates result count (`"3 of 12 headings"` or `"No matching headings"`).
  - `Enter` (`jump`) closes dialog, moves `VirtualCursor` to target, and optionally sets native focus (non-activating) for focusable controls. `Escape` (`cancel`) closes dialog and restores prior cursor offset/node and native window focus without activating anything.
- **Virtual Find in Page (`VirtualFindController` & `VirtualFindState`)**:
  - Searches ONLY admitted non-protected lines of `VirtualBuffer` within `active_modal_range()` (when inside a modal) using Unicode lowercase folding (`to_lowercase()`) and bidi control-character stripping (`\u{200E}`, `\u{200F}`, `\u{202A}..=\u{202E}`, `\u{2066}..=\u{2069}`) so mixed English/Hebrew/Russian queries match reliably regardless of invisible RTL/LTR isolates.
  - Controls: Query box (`query`), `Match case` checkbox (`case_sensitive`), `Search backward` checkbox (`reverse`), live match summary (`status`: e.g. `"4 matches"` / `"No matches"`), `Find` default button (`find`), `Cancel` button (`cancel`).
  - Submitting updates `VirtualFindState` on `NativeReaderRuntime` and jumps to the next/previous match with match number, total count, wrap announcement (`"Wrapping to top"` / `"Wrapping to bottom"`), and line context. Repeat Next/Previous commands (`Insert/CapsLock+F3`/`Shift+F3` on Windows, `Ctrl+Shift+Cmd+J`/`U` on macOS) step through matches without reopening the dialog and without touching AX/UIA.
  - Browser native Find (`Ctrl+F` on Windows, `Cmd+F` on macOS) ALWAYS passes through untouched.

### 3. Native Accessible Secondary Panels (macOS AppKit & Windows Win32)

- **macOS (`crates/allaloud-macos-ui/src/{wire.rs, appkit.m, macos.rs, live_runtime.rs}`)**:
  - Extend `WireState` and `appkit.m` to support:
    - `ControlKind::ListBox` (rendered as native `NSScrollView` + single-column `NSTableView` with full keyboard arrow navigation, VoiceOver accessibility title/label, `Return` activating default button, and programmatic selection updates via `ToUi::DialogItems` / `ToUi::DialogSet`) and `ControlKind::SearchBox` (rendered as `NSTextField` with live `controlTextDidChange:` filtering and Down-arrow focus handoff into the adjacent list).
    - Multi-dialog map in `WireState` and `AAUIShell` (`dialogs: HashMap<u32, DialogSpec>` / `NSMutableDictionary<NSNumber *, AADialog *>`): Control Center keeps `id = 1`, while live tool dialogs (Elements List, Find in Page) open cleanly with `id >= 100` on the AppKit main thread via `dispatch_async(dispatch_get_main_queue(), ...)`.
    - Before presenting a tool panel (`id >= 100`), capture `[NSWorkspace sharedWorkspace].frontmostApplication` (`previousApp`) and restore focus back to `previousApp` on `retire` / `Escape` / `Jump` so focus returns cleanly to Chrome/Safari/Edge!
- **Windows (`crates/allaloud/src/settings_preview.rs` + `AllAloudUI.exe`)**:
  - `AllAloudUI.exe` (`crates/allaloud-ui/src/dialog.rs`) ALREADY supports multiple concurrent modeless `#32770` dialogs (`DIALOGS: Vec<OpenDialog>`), `ControlKind::ListBox`, `ControlKind::SearchBox`, `ControlKind::Choice`, `ControlKind::CheckBox`, `ControlKind::Button`, `ToUi::DialogItems`, and automatic `previous: GetForegroundWindow()` focus restoration on close!
  - Wire a bounded `mpsc::SyncSender<ToUi>` + `FromUi` routing channel between the `settings_preview.rs` Control Center I/O loop and `WindowsLiveRuntimeControl` worker thread: messages with `dialog_id == 1` go to `CanonicalSettingsController`, and messages with `dialog_id >= 100` go directly to the active live `NativeReaderRuntime`'s `web_dialogs` handler.

### 4. Runtime Hardening, Rate Persistence & EN/HE/RU Localization

- **Strict cursor sync (`sync_virtual_cursor_to_native_focus`)**:
  - Return a typed `CursorSyncOutcome` (`SyncedExact`, `SyncedUniqueRoleName`, `AmbiguousRefused`, `StaleDocumentRefused`, `ProtectedRefused`, `NotFound`).
  - Require exact `(app_epoch, expected_doc_revision)` (when provided), reject protected nodes, and require **cardinality == 1** for `dom_id`, `runtime_id`, `macos_element_hash`, and `(role, name)` matches. Never jump to the first of multiple identically named links/buttons or colliding hashes. Always update BOTH `cursor.offset` and `cursor.current_node_id`.
- **Fresh `TextContext` race prevention (Windows & macOS)**:
  - Add `NativeReaderRuntime::clear_stale_native_text(&mut self)` and `NativeReaderRuntime::on_protected_observation(&mut self)`.
  - Before executing any text-reading chord (`SayLine`, `SayWord`, `SayCharacter`, `SayParagraph`, `SaySelectedText`, `SayAll`), refresh `observe_live_interactive_focus` / `scoped_read`:
    - `Err(Protected)` or `obs.is_protected`: call `rt.on_protected_observation()`, revoke input fail-open, skip the chord completely (zero speech).
    - `Err(_)` (timeout / wrong target / stale incarnation): call `rt.clear_stale_native_text()` and skip the chord (never read stale cached text from a prior control).
    - `Ok(obs)` with `focus_fingerprint != last_focus_fp` or `obs.text.is_none()`: update focus state and clear stale text before running the chord so no cached selection/line from the previous control can leak.
- **Speech rate live sink delivery + persistence sync**:
  - In `NativeReaderRuntime::adjust_speech_rate(delta)`: update `voice.rate` AND, when `MultilingualSettings` is active (`mode != Off`), shift every configured per-language `VoiceChoice.rate` (`english`, `hebrew`, `russian`) by `delta` (clamped `-10..=10`), reload the single `MultilingualSpeechPipeline`, and emit the updated `Settings` back to `CanonicalSettingsController` via a runtime settings-sync hook so the Control Center slider updates immediately and isolated profile persistence stays consistent (still strictly refusing to clobber corrupt `settings.toml` or touch unmarked user profiles).
- **EN/HE/RU Localization & Honest Clock**:
  - Add `LocaleFormats::he_il()` and `LocaleFormats::ru_ru()` in `crates/allaloud-core/src/clock.rs` (24-hour `HH:mm`, authentic Hebrew/Russian month & weekday names, zero bidi-corrupted marks).
  - Add `crates/allaloud-runtime/src/l10n.rs` (`UiLocale::{En, He, Ru}` derived from `VoiceSettings` default language / active locale) providing clean localized templates with safe parameter substitution for all live runtime announcements (rate changes, page summary, Elements List, Find in Page, table fallback/unavailable notices, command help, and honest `"Local clock unavailable"` when no platform clock is attached — never fabricating UTC as local time).
  - Ensure all new `allaloud-core` messages live in `crates/allaloud-core/locales/en-US/*.ftl` and pass `crates/allaloud-core/tests/catalog.rs` 7/7.

### 5. Keyboard Audit & Upstream `xa11y` 0.17.2 Disposition

- **Keyboard safety audit**:
  - Widen `TapPolicy` bitmasks from `u32` to `u64` (`crates/allaloud-macos/src/tap_policy.rs`) to accommodate new chords cleanly with full key-down/key-up/repeat symmetry.
  - On Windows (`settings_preview.rs`), tighten `is_sr_reading_chord` per-key modifier checks (e.g. `Shift` allowed ONLY for `Insert+Shift+Down` selection, `Insert+Shift+F3` find previous; never swallow unbound `Insert+Shift+T` or `Ctrl+Alt+<printable AltGr>`). Ensure `CapsLock` used as SR modifier with a chord doesn't leave stale state, and verify `ev.is_repeat` handling and wedged-worker Emergency Stop (`Ctrl+Alt+Shift+Esc`, `Insert/CapsLock+Shift+Esc`, `Ctrl+Shift+Cmd+Esc`).
- **Upstream `xa11y` PR #799 / #800**:
  - Verified crates.io 2026-12-30: all 5 `xa11y*` crates newest version is `0.17.2` (`v0.17.2` = `9bacc9afa3ce`, prior to PR #800 merge `ba0f4f27eca9`).
  - Keep `Cargo.toml` pinned to `=0.17.2`; document exact upgrade checklist, API delta (`xa11y-macos/src/event_plan.rs`), retirement criteria for in-tree workarounds, and matched before/after benchmark protocol in `docs/allaloud/xa11y-upstream-0.17.3-adoption-plan-20261230.md`.
