# Change: Polish Everyday Live Commands, Web Cursor Sync, Audio-Device Recovery & Build Reliability

## Why

Direct audit of the live macOS and Windows runtime loops (`crates/allaloud-runtime/src/native_reader.rs`, `crates/allaloud-macos-ui/src/live_runtime.rs`, `crates/allaloud/src/settings_preview.rs`) and recent CI/VM verification exposed six concrete day-1 usability and reliability defects that directly affect closed-beta screen-reader testers:

1. **Say Selection broken on macOS & Windows**: `NativeReaderRuntime::handle_key_command_with_decision` intercepted `Insert + DownArrow` for Say All without checking `!shift && !ctrl && !alt`, causing `Insert+Shift+Down` (Windows) and `Ctrl+Shift+Cmd+S` (macOS) to launch Say All instead of reading selected text.
2. **Stale web-buffer Say All in native editors**: `NativeReaderRuntime::start_say_all` checked `engine.cursor.buffer.lines` even when `app_mode == AppMode::NativeControl`, causing Say All in TextEdit/Notepad after visiting a browser to read stale web content instead of the native editor document.
3. **Browser Tab/Forms focus desync**: Tabbing across controls or exiting Forms Mode in Chrome/Edge/Safari did not synchronize `VirtualCursor` to the newly focused non-protected element, causing subsequent arrow navigation to jump back to an unrelated line.
4. **Stale Windows reading-chord text & unpolled live audio-device changes**: Windows reading chords (`Insert+Up`, `Insert+Shift+Down`, `Insert+Down`, `Insert+Numpad5`) dispatched without refreshing `TextContext` first; live CoreAudio/WASAPI default-output-device changes (`device_epoch()`) were not monitored in `poll_environment()`.
5. **Missing everyday live commands**: Blind testers cannot adjust speech rate on the fly, check local time/date (`Insert+F12` / `Ctrl+Shift+Cmd+D`), or hear a concise web page summary (`Insert+Ctrl+I` / `Ctrl+Shift+Cmd+G`) during a live session without leaving their app.
6. **Non-elevated Windows `allaloud-setup` unit-test elevation error & hosted CI cold-start flake**: `allaloud-setup` test binaries lack an embedded `asInvoker` manifest (triggering UAC `os error 740` on ordinary Windows desktops), and `xa11y_subscription_tests` used a 15-second PowerShell cold-start deadline that flaked on hosted `windows-2025`.

## What Changes

- **Shared Runtime (`allaloud-runtime`)**:
  - Restrict Say All chord interception strictly to unmodified `Insert + DownArrow` (`!shift && !ctrl && !alt`), restoring `SaySelectedText` (`Insert+Shift+Down` / `Ctrl+Shift+Cmd+S`).
  - Gate virtual-buffer Say All strictly on `AppMode::VirtualBuffer`, reading `last_native_text` in `AppMode::NativeControl`.
  - Add `sync_virtual_cursor_to_native_focus` to keep Browse-mode reading position aligned after `Tab`/`Shift+Tab` or Forms-mode exit without reading protected controls.
  - Monitor `SpeechSink::device_epoch()` inside `poll_environment()` to automatically trigger `on_audio_device_change()` recovery when headphones or audio outputs change mid-session.
  - Add shared live commands: `adjust_speech_rate(delta_step)` (clamped `-10..=10`, immediate live pipeline reload, concise spoken confirmation), `set_clock(...)` + `announce_time_or_date(now_ms)` (single-press time, double-press date), and `announce_page_summary()` (non-sensitive structure counts).
- **macOS (`allaloud-macos`, `allaloud-macos-ui`)**:
  - Add macOS local clock (`localtime_r` via existing `libc` / `objc` or standard bridge) and live chords: `Ctrl+Shift+Cmd+]` / `[` (faster/slower rate), `Ctrl+Shift+Cmd+D` (time/date), `Ctrl+Shift+Cmd+G` (page summary); sync virtual cursor on web focus changes; ensure Say All drains callbacks promptly.
- **Windows (`allaloud`, `allaloud-windows`, `allaloud-setup`)**:
  - Wire `WindowsClock` into `WindowsLiveRuntimeControl`, refresh `TextContext` before text-reading chords, sync virtual cursor on web focus changes, and add live chords: `Ctrl+Alt+PageUp` / `Ctrl+Alt+PageDown` (faster/slower rate), `Insert+F12` (time/date), `Insert+Ctrl+I` (page summary).
  - Embed `allaloud-setup.manifest` on Windows MSVC test targets in `crates/allaloud-setup/build.rs`.
  - Extend `xa11y_subscription_tests` PowerShell fixture cold-start deadline to 30 seconds with stderr diagnostics.
- **Documentation & Closed-Beta Packages**:
  - Update in-app Command Reference, `READ-ME-FIRST.txt`, `closed-beta-onboarding-guide.{md,txt,html}`, `closed-beta-invitation-email.md`, `handoff.md`, and `roadmap.md`; rebuild and re-qualify 7/7 CI `--release` packages.

## Impact

- Preserves unmodified crates.io `xa11y* = 0.17.2` (12/12), frozen `corpus/` (zero diff), exact structural/UIA ratchets (`uia_outside_xa11y == 249`, `uia_relocated_bridge == 24`), zero `.unwrap()`/`.expect()`/`panic!`, Off-by-default launch, and fail-open password/Secure-Input/UAC privacy.
- Does not merge `main`, publish a public release, or send emails without owner approval.
