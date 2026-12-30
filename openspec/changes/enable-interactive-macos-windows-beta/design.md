# Design: Interactive End-to-End Beta on macOS and Windows

## 1. Core Safety & Privacy Architecture

1. **Strict Off-by-Default & Opt-In Session**:
   - Launching `AllAloud.app` (macOS) or `Launch-AllAloud-Private-Beta.ps1` / `okur.exe control-center` (Windows) never starts a screen-reader session, installs a global keyboard hook, or reads desktop UI until the user clicks **Start AllAloud Session** (or **Test Voice** for a single local voice check).
   - Once started in the live Control Center, the default session limit is **Continuous (until Stop)** (index `3`), while 15s / 30s / 60s bounded test options remain selectable.
2. **Pre-Read Privacy & Password Silence**:
   - On macOS: `IsSecureEventInputEnabled()` and `aar_element_is_protected` (`AXSecureTextField` / `AXSecureText` subrole) are evaluated BEFORE reading title, description, value, or text; when protected, `TapAuthority` revokes fail-open and zero keystrokes are echoed or dispatched to the engine.
   - On Windows: `desktop::is_secure_desktop`, `native_window_text_allowed` (`ES_PASSWORD`), and `uia_bridge::text_acquisition_allowed` (`UIA_IsPasswordPropertyId == VARIANT_FALSE`) are evaluated BEFORE reading text/value; when protected, `target_gate::revoke` forces fail-open and zero keystrokes are echoed or forwarded.
3. **Fail-Open Keyboard Interception Contract**:
   - Ordinary typing, arrow keys, `Tab`, `Enter`, `Backspace`, `Delete`, `Escape` (in menus/dialogs), `Alt`, `Win`, and `Cmd` shortcuts ALWAYS return `PassThrough` (`false` on macOS, `KeyAction::PassThrough` on Windows) immediately in the low-level hook callback, never blocking OS or app input.
   - Only explicit screen-reader command chords (`Ctrl+Shift+Cmd+<key>` on macOS; `Insert`/`CapsLock`+<key> on Windows) are consumed, and ONLY when the target is positively verified ordinary and not emergency-stopped.
   - `Control` key-down immediately cancels speech and Say All while passing through untouched.
   - Emergency Stop works both from the Control Center button AND via a dedicated lock-free hotkey (`Ctrl+Shift+Cmd+Escape` on macOS; `Ctrl+Alt+Shift+Escape` / `Insert+Shift+Escape` on Windows) evaluated before any worker lock.

## 2. End-to-End Menu & Text-Editor Announcement Loop

### macOS (`MacLiveRuntimeControl` + `reader_native.m`)
- **Menu & Focus Resolution**:
  1. Check `app_el`'s `kAXMenuBarAttribute` and `kAXExtrasMenuBarAttribute` for an active/selected `AXMenuBarItem`, descending into any open `AXMenu` child's `kAXSelectedChildrenAttribute` (and open submenus) to obtain the currently highlighted `AXMenuItem` (title, checked mark, command shortcut, submenu presence, enabled state).
  2. Otherwise read `app_el`'s `kAXFocusedUIElementAttribute`, falling back safely to `AXUIElementCreateSystemWide()`'s `kAXFocusedUIElementAttribute` (with live PID + non-protected verification) so Spotlight, Dock, sheets, and menu extras announce cleanly.
  3. Re-read on `AXObserver` signals (`FocusedUIElementChanged`, `FocusedWindowChanged`, `TitleChanged`, `SelectedTextChanged`, `ValueChanged`, plus optional `MenuOpened`, `MenuClosed`, `SelectedChildrenChanged`, `SelectedRowsChanged`), on passive keyboard signals from `ScopedEventTap`, or on the 25 ms bounded poll tick.
- **TextEdit / Text-Field Editing**:
  - Maintain `last_focus_sig` (`(element_hash, role, name, checked, selected)`) separately from `last_text_sig` (`(text_hash, caret, selection)`).
  - Focus/menu signature change -> `rt.handle_native_focus(...)`.
  - Same text control with pending edit/navigation key or changed caret/selection/text -> `rt.handle_native_text_context(..., after_key)` feeding `ScreenReaderEngine::handle_accessibility_event(&AccessibilityEvent::TextContext(...))` so characters, words, lines, selections, and deletions speak accurately.
  - Printable typing keys from `ScopedEventTap` (only when ordinary & non-protected, carrying Unicode text from `CGEventKeyboardGetUnicodeString` without logging or retaining secrets) route through `rt.handle_key_command_with_decision(...)` to drive `ScreenReaderEngine`'s `TypingEcho` (`Characters`, `Words`, `Both`, or `None`).

### Windows (`WindowsLiveRuntimeControl` + `scoped_reader.rs` + `hook/windows.rs`)
- **UIA Focus, Menus & Text Editing**:
  - `observe_live_interactive_focus` reuses `uia_capture::automation()`, `uia_capture::focus_chain()`, `focus_event_from_chain()`, and `text_context::read_focused()` inside `okur-windows/src/scoped_reader.rs` (zero new `IUIAutomation` identifier lines, preserving `.agents/structure-baseline.json`).
  - Computes a deterministic non-zero `focus_fingerprint` from UIA `runtime_id` (or `(hwnd, control_type, name, pos_in_set)` fallback) so every Start Menu tile, Taskbar item, Explorer row, Notepad menu bar/popup item, Save dialog control, and Settings item announces on every arrow/Tab move.
  - On ordinary editable text surfaces (classic `Edit`, Windows 11 Notepad `RichEditD2DPT`, Search boxes, UIA `Document`/`Edit`), attaches live `TextContext` (`text`, `caret`, `selection`, `line`) after pre-read password verification.
- **Keyboard Hook (`WindowsKeyboardHook`)**:
  - Spawned inside `WindowsLiveRuntimeControl` on Start and cleanly stopped on Stop/Emergency Stop.
  - Callback is strictly non-blocking: checks `emergency_flag` / `target_gate`, handles `Control` interrupt and Emergency Stop chord immediately, sends `KeyEvent` over a bounded `mpsc::SyncSender` to the worker thread, and returns `PassThrough` for all ordinary keys (and `Consume` only for verified screen-reader chords on ordinary targets).
  - Worker drains key events, updates `ScreenReaderEngine` (typing echo + `pending_edit`), waits briefly (or reacts on WinEvent) for the app to apply the keystroke, re-reads `observe_live_interactive_focus`, and calls `rt.handle_native_text_context(..., after_key: true)` to announce character/word/line/selection/deletion changes.

## 3. Control Center Test Voice & Release Packaging

- `RuntimeSessionControlPort::test_voice(&mut self, settings: &Settings) -> Result<String, String>` plays a short local test phrase using the draft voice/rate/volume (and EN/HE/RU sample if Auto multilingual mode is enabled) without activating global hooks.
- `.github/workflows/xa11y-foundation.yml` builds optimized `--release` binaries for macOS `AllAloud.app` (`okur-macos-ui --release`) alongside the already-added `--release` Windows x64 and ARM64 archives.
