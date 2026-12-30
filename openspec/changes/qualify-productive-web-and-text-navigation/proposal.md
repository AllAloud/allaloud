# Change: Qualify Productive Everyday Web & Text Navigation and Closed-Beta Hardening

## Why

AllAloud's interactive closed-beta candidate (`6c11e3d4`, hosted CI `52818317446` 7/7 green) established native menus, text editors, object review, incremental web document synchronization, causal live regions, nested modal unwinding, and complete `AllAloud` rebranding on macOS Apple Silicon and Windows x64/ARM64. However, a direct audit of the live desktop loops and shared runtime identified essential gaps blocking genuinely productive everyday web and text reading:

1. **Missing everyday web tools on the live keyboard/UI paths**: Users cannot yet open a native, accessible **Elements List** (headings, links, landmarks, form controls, buttons, tables) with live filtering and safe jump/cancel, invoke AllAloud's **Virtual Find in Page** (distinct from browser `Ctrl+F`/`Cmd+F`, Unicode/RTL-safe across EN/HE/RU, modal/privacy-scoped, with wrap & cancel/restore), or traverse real **semantic HTML/ARIA tables** with merged cells (`colspan`/`rowspan`), header associations, empty cells, nested tables, irregular rows, and virtualized ARIA indices (`aria-rowindex`/`aria-colindex`/`aria-rowcount`/`aria-colcount`).
2. **Concrete correctness and persistence bugs uncovered in audit**:
   - `NativeReaderRuntime::sync_virtual_cursor_to_native_focus` lacked document/epoch verification, left `current_node_id` stale, and arbitrarily jumped to the first match when duplicate `macos_element_hash` or `(role, name)` pairs existed.
   - Live Windows (`settings_preview.rs`) and macOS (`live_runtime.rs`) `TextContext` refreshes before reading chords silently fell through to stale cached text from a prior control when the fresh observation failed, focus shifted, or became protected.
   - `NativeReaderRuntime::adjust_speech_rate` updated only `VoiceSettings.rate`, failing to reach active per-language `VoiceChoice.rate` bindings in Multilingual `Auto`/`MetadataOnly` mode and failing to synchronize back to `CanonicalSettingsController` / isolated profile persistence.
   - `announce_time_or_date` silently fell back to UTC when no native clock was attached instead of honestly reporting clock unavailability, and live runtime strings/help/clock formats lacked EN/HE/RU localization.
   - Keyboard interception needed an explicit audit of `CapsLock`/AltGr/auto-repeat/modified-chord symmetry and guaranteed pass-through of unrelated OS/browser shortcuts.
3. **Upstream `xa11y` PR #799 / #800 release status**: Upstream merged PR #799 (`489d4851`) and maintainer refinement PR #800 (`ba0f4f27`, `xa11y-macos/src/event_plan.rs`), but crates.io latest published version for all 5 `xa11y*` crates remains `0.17.2` (latest tag `v0.17.2` at `9bacc9afa3ce`). Per ADR 001, AllAloud stays strictly on unmodified crates.io `=0.17.2` without temporary Git overrides, vendoring, or forks, and documents the exact adoption & before/after measurement plan for the next official registry release.

## What Changes

- **Shared semantic table engine & AX/UIA plumbing (`allaloud-core`, `allaloud-windows-model`, `allaloud-macos`)**:
  - Propagate real table coordinates, spans, counts, headers, captions, and ARIA row/col indices from macOS AX (`AXRowIndexRange`, `AXColumnIndexRange`, `AXRowCount`, `AXColumnCount`, `AXColumnHeader`/`AXRowHeader`, `AXARIARowIndex`/`AXARIAColIndex`/`AXARIARowCount`/`AXARIAColCount`) and Windows UIA (`grid_row`, `grid_column`, `grid_row_span`, `grid_column_span`, `grid_row_count`, `grid_column_count`, `aria-rowindex`/`aria-colindex`/`aria-rowcount`/`aria-colcount`) into `AomNode`.
  - Upgrade `VirtualBuffer` / `linearize.rs` / `VirtualCursor` to build a span-aware 2D occupancy grid supporting `thead`/`tbody`/`tfoot` row-group wrappers, merged cells, empty cells, nested tables (innermost table selection), irregular/jagged rows, virtualized ARIA coordinates (never fabricating unavailable coordinates), and honest fallback announcements.
- **Shared Unicode/RTL Virtual Find & Elements List controllers (`allaloud-runtime`)**:
  - Add neutral `web_dialogs.rs` (`ElementsListController` + `VirtualFindController`) emitting standard `ToUi`/`FromUi` dialogs bound to `(AppIdentity, app_epoch, DocumentIdentity, doc_revision, modal_depth)`.
  - Elements List covers Headings, Links, Landmarks, Form Controls, Buttons, and Tables; fast live filtering, result counts, safe Jump (virtual cursor + optional non-activating native focus), explicit Activate button, Escape cancel/restore, DOM mutation re-resolution, and strict pre-read privacy redaction.
  - Virtual Find searches admitted non-protected buffer lines (modal-scoped when inside a dialog, zero AX/UIA calls per keystroke), supports Unicode case folding and RTL/LTR bidi-mark normalization across EN/HE/RU, next/previous match, wrap indication, match count/context, and cancel/restore.
- **Native accessible UI & live keyboard routing (`allaloud-macos`, `allaloud-macos-ui`, `allaloud`, `allaloud-ui`)**:
  - Extend macOS AppKit flat renderer (`wire.rs`, `appkit.m`, `macos.rs`) to host concurrent secondary tool panels (Elements List and Find in Page) alongside the Control Center with native `NSTableView` (`ListBox`), `NSSearchField`/`NSTextField`, `NSPopUpButton`, VoiceOver announcements, keyboard navigation, and focus restoration to the previous app on close/cancel.
  - Route live Windows Elements List (`Insert/CapsLock+F7`, plus `F6` Headings / `F5` Form Controls) and Virtual Find (`Insert/CapsLock+Ctrl+F`, `Insert/CapsLock+F3`/`Shift+F3`) through the existing `AllAloudUI.exe` Win32 `#32770` helper while keeping `Ctrl+F` pass-through to the browser.
  - Route live macOS Elements List (`Ctrl+Shift+Cmd+E`) and Virtual Find (`Ctrl+Shift+Cmd+F`, Next/Prev `Ctrl+Shift+Cmd+J`/`U`) plus expanded table chords (`Ctrl+Option+Arrows`, `Home`/`End`, `Shift+Arrows`, `C` current cell) while keeping `Cmd+F` pass-through to the browser.
- **Correctness, privacy, rate persistence, and EN/HE/RU localization fixes**:
  - Require `(app_epoch, doc_revision)` and unambiguous identity in `sync_virtual_cursor_to_native_focus`; refuse arbitrary jumps on ambiguity or staleness.
  - Clear stale `last_native_text` and abort/suppress reading chords on protected focus, observation failure, or focus change in both Windows and macOS live loops.
  - Apply `adjust_speech_rate` consistently to both default and active multilingual per-language rates and propagate rate updates back to `CanonicalSettingsController` / isolated profile persistence without clobbering corrupt files.
  - Add EN/HE/RU localization for runtime announcements, clock `LocaleFormats` (`en_us`, `he_il`, `ru_ru`), help/UI labels, and honest unavailable-clock reporting (never mislabeling UTC as local time).
  - Audit and harden `CapsLock`, AltGr, auto-repeat, key-up symmetry, Say All modal/focus cancellation, and wedged-worker Emergency Stop.
- **Verification, OpenSpec housekeeping, refreshed packages & private distribution manifest**:
  - Expand unit, regression, negative privacy, large dynamic table/document, and real native macOS (AppKit/Chrome/WKWebView + safe Safari disposition) & Windows 11 ARM64 VM (WinForms/Edge) `--release` fixtures and matched before/after benchmarks.
  - Pass strict fmt, Clippy, source/layer/structure ratchets, strict OpenSpec validation, and all 7 hosted CI jobs.
  - Selectively archive completed OpenSpec changes whose acceptance evidence is complete while preserving open human/physical/signing gates.
  - Produce refreshed `--release` closed-beta ZIPs (retaining `6c11e3d4` fallback), a clear private distribution manifest, and updated EN/HE/RU onboarding guides and invitation drafts without public publication or sending emails.

## Impact

- Affected crates: `allaloud-core`, `allaloud-runtime`, `allaloud-windows-model`, `allaloud-windows`, `allaloud-macos`, `allaloud-macos-ui`, `allaloud`.
- Preserves unmodified crates.io `xa11y* = 0.17.2` (12/12), frozen `corpus/` (0 diff), Linux X11 foundation (no regressions, Wayland stays HOLD), exact structural ratchets (`uia_outside_xa11y = 249`, `uia_relocated_bridge = 24`, `platform_cfg_sites = 1`, `neutral_platform_cfg = 0`), and all unresolved human/physical/signing/publication gates.
