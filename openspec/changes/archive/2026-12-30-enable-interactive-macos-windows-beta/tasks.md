## 1. OpenSpec & Shared Runtime Interactive Support

- [x] 1.1 Audit macOS AX/`CGEventTap`, Windows UIA/`WH_KEYBOARD_LL`, and `NativeReaderRuntime` gaps preventing live menu + text-editor usage.
- [x] 1.2 Create and strictly validate `enable-interactive-macos-windows-beta` OpenSpec change (`openspec validate --all --strict`).
- [x] 1.3 Extend `NativeReaderRuntime` (`crates/okur-runtime/src/native_reader.rs`) with `announce_session_status`, `handle_native_text_context`, `handle_native_menu_event`, `set_typing_echo`, and full unit/integration tests covering menu navigation, typing echo, arrow caret/line/word/selection reading, Backspace/Delete, and protected password silence.
- [x] 1.4 Extend `CanonicalSettingsController` (`crates/okur-runtime/src/settings_controller.rs`) with **Test Voice** (`runtime.test_voice`), **Typing Echo** (`typing_echo`), and live Control Center default **Continuous (until Stop)** duration (index `3`), preserving Off-by-default startup and all existing profile/cancel/reset/corrupt-file tests.

## 2. macOS Live Interactive Beta (`AllAloud.app`)

- [x] 2.1 Extend `crates/okur-macos/src/reader_native.m` and `reader_native.rs` with pre-read-safe active menu bar/popup/submenu inspection (`AXMenuBar` / `AXMenu` / `AXMenuItem`), system-wide focus fallback (Spotlight/Dock/sheets), rich control value/state reading, and optional `AXObserver` menu/selection notifications.
- [x] 2.2 Extend `ScopedEventTap` (`reader_native.m`, `reader_native.rs`, `commands.rs`) with safe pass-through passive key observation (`Control` interrupt, arrows/Home/End/Backspace/Delete/Enter/Tab, printable typing echo on ordinary non-protected targets only, and lock-free `Ctrl+Shift+Cmd+Escape` emergency stop).
- [x] 2.3 Wire `MacLiveRuntimeControl` (`crates/okur-macos-ui/src/live_runtime.rs`) with Test Voice, `"AllAloud started"`/`"AllAloud stopped"` cues, live `ScopedEventTap` (gracefully degrading if Input Monitoring is not granted), full menu/focus/TextEdit caret/line/word/selection/typing loop, and real macOS headless/isolated verification.

## 3. Windows Live Interactive Beta (`AllAloud-windows-private-beta-*-release.zip`)

- [x] 3.1 Add pre-read-private `observe_live_interactive_focus` in `crates/okur-windows/src/scoped_reader.rs` (zero new `IUIAutomation` call sites) returning UIA element fingerprints, rich `FocusEvent` (Start Menu, Taskbar, Explorer, Notepad menus/editor, dialogs, modern UIA apps), and `TextContext` (`text`, `caret`, `selection`, `line`).
- [x] 3.2 Expand `WindowsWinEventMetadataSubscriptions` (`crates/okur-windows/src/runtime_adapter.rs`) with zero-value menu (`EVENT_SYSTEM_MENUSTART`/`MENUEND`/`MENUPOPUPSTART`/`MENUPOPUPEND`) and text-selection (`EVENT_OBJECT_TEXTSELECTIONCHANGED`) WinEvents.
- [x] 3.3 Wire `WindowsLiveRuntimeControl` (`crates/okur/src/settings_preview.rs`) with Test Voice, `"AllAloud started"`/`"AllAloud stopped"` cues, fail-open `WindowsKeyboardHook` (`WH_KEYBOARD_LL` with `Control` interrupt, `Ctrl+Alt+Shift+Escape`/`Insert+Shift+Escape` emergency stop, pass-through typing echo & editing keys, `Insert`/`CapsLock` reading commands), and UIA menu/Notepad interactive loop.
- [x] 3.4 Update Linux `LinuxLiveRuntimeControl` (`crates/okur/src/linux_control.rs`) to implement `test_voice` and keep Linux Control Center tests 100% green.

## 4. Optimized `--release` Packaging, Full Qualification & Handoff

- [x] 4.1 Update `.github/workflows/xa11y-foundation.yml` to build optimized `--release` macOS `AllAloud.app` alongside `--release` Windows x64 & ARM64 private-beta candidate archives (30-day retention, CI artifacts only — no public release).
- [x] 4.2 Run strict `cargo fmt --all --check`, `cargo clippy --all-targets --all-features -- -D warnings -D clippy::indexing_slicing -D clippy::string_slice`, `check-xa11y-registry.py`, `openspec validate --all --strict`, `tests/packaging`, local macOS Apple Silicon `--release` `AllAloud.app` verification, and full 7-job hosted CI (`52648762931`, commit `3ced7652`: `windows-2025`, `windows-11-arm`, `macos-15`, `ubuntu-24.04`, `ubuntu-24.04-arm`, portable replay, integrity).
- [x] 4.3 Update `docs/allaloud/handoff.md` and deliver verified `--release` macOS and Windows x64/ARM64 package receipts and clear interactive testing instructions.
