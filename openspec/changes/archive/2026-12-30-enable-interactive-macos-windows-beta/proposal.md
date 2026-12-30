# Change: Enable Interactive End-to-End Beta on macOS and Windows

## Why

The current `AllAloud.app` (macOS Apple Silicon) and `AllAloud-windows-private-beta-*.zip` (Windows x64/ARM64) candidates establish the Control Center UI, native offline voice pipelines, pre-read privacy gates, and fail-open emergency stop, but a user cannot yet perform an actual end-to-end daily task solely by ear:

1. Opening the Settings Preview (`--settings-preview`) is intentionally silent, while even the live Control Center (`--control-center`) offers no **Test Voice** button, defaults to a 15-second session timeout, and plays no spoken confirmation when started.
2. Live keyboard hooks (`CGEventTap` on macOS, `WH_KEYBOARD_LL` on Windows) are not spawned inside the Control Center runtime sessions yet, so `Control` speech interruption, typing echo, arrow-key caret/line/word/selection announcements, and screen-reader reading commands do not trigger from other applications.
3. On macOS, `aa_macos_scoped_read` only inspects the frontmost app's `AXFocusedUIElement` and ignores open menu bars (`AXMenuBar` / `AXMenu` / `AXMenuItem`), submenus, Spotlight/Dock system-wide focus, and caret/text updates when `element_hash` stays constant inside TextEdit.
4. On Windows, `WindowsLiveRuntimeControl` keys on Win32 `focus_hwnd_raw` and only invokes UIA focus chains for File Explorer, leaving Windows 11 Start Menu, Taskbar, Notepad menus and RichEditD2DPT text editing, Settings, and single-HWND UIA dialogs/apps silent during internal navigation and editing.

## What Changes

- **Shared `NativeReaderRuntime` & `CanonicalSettingsController` (`okur-runtime`)**:
  - Add `announce_session_status` (for `"AllAloud started"`, `"AllAloud stopped"`, and Control Center cues), `handle_native_text_context` (feeding `AccessibilityEvent::TextContext` / `FieldText` into `ScreenReaderEngine` with pre-read privacy and epoch checks), `handle_native_menu_event` (`MenuEvent`), and live `TypingEcho` application on start and reload.
  - Add a **Test Voice** button (`runtime.test_voice`) and **Typing Echo** selector (`Off`, `Characters`, `Words`, `Characters and words`) to `CanonicalSettingsController`, and default the live Control Center session limit to **Continuous (until Stop)** while keeping bounded 15s/30s/60s options and the strict **Off** startup default.
- **macOS Live Interactive Beta (`okur-macos`, `okur-macos-ui`)**:
  - Extend `aa_macos_scoped_read` and `ScopedAxObserver` to read open macOS menu bar items, app menus, submenus (title, checked mark, submenu indicator, enabled state), Spotlight/Dock system-wide focus (strictly pre-read privacy gated), control values (`AXPopUpButton`/`AXComboBox`/`AXSlider`/`AXDisclosureTriangle`), and live TextEdit text/caret/line/selection updates.
  - Wire fail-open `ScopedEventTap` (`CGEventTap`) into `MacLiveRuntimeControl` when Input Monitoring is available (gracefully keeping focus/menu/TextEdit reading active if Input Monitoring is not yet granted): `Control` interrupts speech pass-through, ordinary typing/arrows/editing always pass through untouched while driving typing echo and post-key caret/line/word/selection/deletion announcements (strictly silenced on password/Secure Input targets), and explicit `Ctrl+Shift+Cmd` reading commands + `Ctrl+Shift+Cmd+Escape` lock-free emergency stop work from any app.
- **Windows Live Interactive Beta (`okur-windows`, `okur`)**:
  - Add pre-read-private `observe_live_interactive_focus` in `okur-windows/src/scoped_reader.rs` reusing existing `uia_capture::focus_chain`, `focus_event_from_chain`, and `text_context::read_focused` (zero new `IUIAutomation` call sites, preserving `.agents/structure-baseline.json`) with stable element fingerprints (`runtime_id` fallback) and `TextContext` reading so Start Menu, Taskbar, File Explorer, Notepad menus & editor (classic Win32 and Windows 11 RichEditD2DPT), and dialogs announce every focus move, menu item, caret/line/word/selection move, and edit.
  - Expand `WindowsWinEventMetadataSubscriptions` (zero-value integer metadata only) with menu and text-selection WinEvents (`EVENT_SYSTEM_MENUSTART`/`MENUEND`/`MENUPOPUPSTART`/`MENUPOPUPEND`, `EVENT_OBJECT_TEXTSELECTIONCHANGED`).
  - Wire fail-open `WindowsKeyboardHook` (`WH_KEYBOARD_LL`) into `WindowsLiveRuntimeControl` with non-blocking pass-through for all ordinary typing, arrows, `Win`, `Alt`, and shortcuts, immediate `Control` speech interruption, typing echo + post-key `TextContext` feedback on ordinary non-password fields, `Insert`/`CapsLock` reading commands (`T` title, `Tab` focus, `Up` line, `Down` Say All, `Shift+Down` selection), and `Ctrl+Alt+Shift+Escape` / `Insert+Shift+Escape` independent emergency stop.
- **Optimized `--release` Packages**:
  - Stage optimized `--release` `AllAloud.app` (macOS Apple Silicon) and `AllAloud-windows-private-beta-{x64,arm64}-release.zip` (Windows x64 & ARM64) as CI artifacts (not public releases), preserving `xa11y* = 0.17.2` unmodified registry dependencies and all safety invariants.

## Impact

- Affected crates: `okur-runtime`, `okur-macos`, `okur-macos-ui`, `okur-windows`, `okur`, plus `.github/workflows/xa11y-foundation.yml` and packaging/qualification tests.
- Preserves existing Linux X11 qualification, unmodified published `xa11y* = 0.17.2`, fail-open keyboard safety, pre-read password privacy, and unresolved owner physical acceptance gates.
