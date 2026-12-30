# Design: Desktop Productivity and Closed-Beta Reliability Hardening

## Architectural Principles
- **Reuse existing layers**: Extend `NativeReaderRuntime`, `l10n.rs`, `AppSnapshot`/`reader_native.m`, `MacLiveRuntimeControl`, and `WindowsLiveRuntimeControl` directly without introducing duplicate runtimes, parallel planners, or redundant trait layers.
- **Fail-closed privacy, fail-open keyboard**: Protected/password targets remain strictly silent for focus, text, review, AND clipboard action feedback. Keyboard interception always revokes to fail-open when paused, protected, unfocused, or stopped.
- **Zero clipboard content inspection**: Clipboard feedback (`Copied`, `Cut`, `Pasted`, `Selected all`, `Undone`) is triggered purely from observed pass-through shortcut intent on an admitted non-protected control — AllAloud NEVER reads the OS pasteboard/clipboard contents, so secrets copied elsewhere can never enter logs, memory, or speech.
- **Exact structural ratchets & ADR 001**: Zero new `IUIAutomation` call sites outside `xa11y` (`uia_outside_xa11y == 249`, `uia_relocated_bridge == 24`, `platform_cfg_sites == 1`, `neutral_platform_cfg == 0`), and unmodified crates.io `xa11y* = 0.17.2`.

## Component Design

### 1. Shared Runtime (`crates/allaloud-runtime/src/{native_reader.rs, l10n.rs}`)
- **Pause / Resume Reading**:
  - `reading_paused: bool` on `NativeReaderRuntime`.
  - `toggle_pause_reading(&mut self, now_ms: u64) -> bool`:
    - When pausing: stops active speech/Say All, revokes keyboard input authority to fail-open, sets `reading_paused = true`, and speaks localized `"AllAloud paused"` (EN/HE/RU).
    - While paused: focus, menu, text, live-region, and non-control key events return `EventDisposition::DroppedNotRunning` without speaking or intercepting ordinary keys; `toggle_pause_reading` and `emergency_stop` remain active.
    - When resuming: sets `reading_paused = false`, re-admits current valid non-protected app if present, and speaks localized `"AllAloud resumed"` (EN/HE/RU).
- **Privacy-Safe Clipboard Action Feedback**:
  - `ClipboardAction { Copy, Cut, Paste, SelectAll, Undo }`.
  - `announce_clipboard_action(&mut self, action, admission, now_ms)`:
    - Immediately returns `DroppedProtected` if `admission != Admission::Ordinary` or if paused/not running.
    - Speaks concise localized EN/HE/RU cue (`Copied`, `Cut`, `Pasted`, `Selected all`, `Undone` — zero clipboard text read).
- **IME Composition Boundary Guard**:
  - `ime_composing: bool` on `NativeReaderRuntime`.
  - `set_ime_composing(&mut self, composing: bool)`: while `true`, `handle_native_text_context` updates cached text silently without emitting garbled pre-edit typing/caret diffs; when `composing` transitions `true -> false`, the next text update announces the committed text cleanly.

### 2. macOS Native Desktop Semantics (`crates/allaloud-macos/src/{reader_native.m, reader_native.rs, commands.rs}`, `crates/allaloud-macos-ui/src/live_runtime.rs`)
- **`aar_element_is_protected` fix**: Allow `AXComboBox` in the `kAXErrorNoValue`/`kAXErrorAttributeUnsupported` non-secure allowlist alongside `AXTextArea`, `AXTextField`, `AXSearchField` (still rejecting any `Secure`/`Password`/`AXUnknown` subrole).
- **Extended `AAReaderSnapshot` / `AppSnapshot` fields**:
  - `checked: i8` now supports `-1` (none), `0` (unchecked), `1` (checked), `2` (mixed/indeterminate when `AXValue` is `2` or `-1` on `AXCheckBox`).
  - `level: u8` from `AXDisclosureLevel` (for `AXRow`/`AXOutlineRow` inside `AXOutline`, 1-based depth when present).
  - `pos_in_set: u32`, `size_of_set: u32` (bounded lookup of index/count among owned siblings for rows/tabs/radio buttons/menu items, capped at 64 children to stay O(1) bounded).
  - `in_dialog: bool` when focused window has `AXRole="AXSheet"` or `AXSubrole` in `{"AXDialog", "AXSystemDialog", "AXSheet"}`.
  - `ime_composing: bool` when `kAXMarkedTextRangeAttribute` (`AXMarkedTextRange`) has `length > 0` on text-bearing controls.
- **Role mapping**: `map_ax_role_with_subrole(role, subrole)` maps `("AXRadioButton", Some("AXTabButton"))` -> `Role::Tab`, `"AXPopUpButton"` -> `Role::ComboBox`, `"AXOutline"` -> `Role::Tree`, `"AXOutlineRow"` -> `Role::TreeItem`.
- **Keyboard & Live Loop**:
  - Add `Command::TogglePause` (`Ctrl+Shift+Cmd+P`) and non-consuming pass-through observation of `Cmd+C/X/V/A/Z` in `ScopedEventTap` (`live_runtime.rs`), never consuming the shortcut so the OS/app performs the real clipboard/edit action.
  - Clear `last_focus_sig`, `last_text_sig`, `ime_composing`, and `pending_key_read_deadline` on protected transitions, app switches, or pause.

### 3. Windows Native Desktop Hardening (`crates/allaloud/src/settings_preview.rs`, `crates/allaloud-windows/src/native_lab_tests.rs`)
- Wire `Insert/CapsLock+Shift+P` -> `toggle_pause_reading()` (revoking `WindowsKeyboardHook` interception to fail-open while paused and restoring on resume).
- Observe pass-through `Ctrl+C/X/V/A/Z` (without consuming, excluding `Alt`/AltGr and `Shift` except `Ctrl+Shift+Z`) on ordinary non-protected controls to emit `announce_clipboard_action` without reading Windows clipboard memory.
- Keep `WindowsLiveRuntimeControl` resilient against disappearing HWNDs, stale incarnations, and rapid focus churn.

### 4. End-to-End Desktop Qualification & Isolated Upgrade/Recovery Rehearsal
- Expand `tests/macos/BetaLabFixture.m` + `macos-lab` and `crates/allaloud-windows/src/native_lab_tests.rs` with full owned desktop fixtures (multi-window, modal sheet/dialog + focus restore, combo box, tabs, tree/outline levels, list + search filter, checkbox unchecked/checked/mixed, radio buttons, disabled button, context menu, multiline EN/HE/RU edit, password canary, rapid focus churn, disappearing element, pause/resume, emergency stop).
- Add narrow disposable real-app smoke tests (Windows VM Notepad + Explorer with temp directory/file; macOS safe check).
- Run isolated install -> configure -> upgrade from `dist/closed-beta-6c11e3d4/` -> relaunch -> verify preserved settings -> clean uninstall rehearsals on both macOS and Windows 11 ARM64 VM.
