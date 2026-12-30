# Design: Everyday Live Commands, Web Cursor Sync, Audio-Device Recovery & Build Reliability

## 1. Shared Runtime Fixes (`crates/allaloud-runtime/src/native_reader.rs`)

1. **Say Selection vs Say All Chord Guard**:
   - Intercept Say All ONLY when `key.is_down && key.modifiers.insert && !key.modifiers.shift && !key.modifiers.ctrl && !key.modifiers.alt && !key.modifiers.win && key.key == Key::DownArrow`.
   - `Insert+Shift+Down` falls through to `ScreenReaderEngine::handle_key_event`, which speaks the active selection (`SaySelectedText`) using fresh `TextContext`.
2. **Mode-Scoped Say All**:
   - In `start_say_all`: read `self.engine.cursor.buffer.lines` ONLY when `self.engine.app_mode == AppMode::VirtualBuffer`; when `AppMode::NativeControl`, read lines from `self.last_native_text` from the caret forward.
3. **Web Focus -> Virtual Cursor Synchronization**:
   - `sync_virtual_cursor_to_native_focus(macos_hash: Option<u64>, runtime_id: Option<&str>, role: &Role, name: Option<&str>) -> bool`:
     - Active ONLY in `AppMode::VirtualBuffer`. Never matches password/protected nodes.
     - Matches in strict specificity order: (1) exact `macos_element_hash` attribute, (2) exact `uia_runtime_id` / `runtime_id` attribute, (3) unique `(role, trimmed non-empty name)` fallback.
     - Updates `self.engine.cursor.offset` to the matched node's `start_offset` so subsequent arrow/quick-key Browse navigation continues seamlessly from the focused control.
4. **Automatic Audio-Device Change Recovery**:
   - `NativeReaderRuntime` stores `last_audio_device_epoch: u64` initialized from `speech.sink().device_epoch()`.
   - On every `poll_environment()` while running, if `current != last_audio_device_epoch`, update `last_audio_device_epoch` and invoke `on_audio_device_change()` (cancelling stale Say All and resetting the native output device cleanly).
5. **Live Everyday Commands**:
   - `adjust_speech_rate(delta_step: i32) -> EventDisposition`: clamps `voice.rate` in `-10..=10`, calls `reload_settings`, and announces `"Speech rate {percent} percent"` (or `"Minimum/Maximum speech rate"` at clamp bounds).
   - `set_clock(Box<dyn Clock>)` + `announce_time_or_date(now_ms: u64) -> EventDisposition`: single press speaks local short time (`LocaleFormats::time`); second press within 1500 ms speaks local long date (`LocaleFormats::date`), falling back safely to UTC if no platform clock is wired.
   - `announce_page_summary() -> EventDisposition`: in `AppMode::VirtualBuffer`, counts non-protected headings, links, landmarks, form controls, and tables from the active `VirtualBuffer` and speaks a single concise summary; outside a web document announces `"Not in a web document."`.

## 2. Platform Wiring & Build Reliability

- **macOS (`crates/allaloud-macos`, `crates/allaloud-macos-ui`)**:
  - `Command`: add `RateFaster` (`Ctrl+Shift+Cmd+]`, code 30), `RateSlower` (`Ctrl+Shift+Cmd+[`, code 33), `TimeOrDate` (`Ctrl+Shift+Cmd+D`, code 2), `PageSummary` (`Ctrl+Shift+Cmd+G`, code 5).
  - Local clock using `NSDate` / `CFDate` or POSIX `localtime_r` (safe FFI with zero `.unwrap()`) passed to `NativeReaderRuntime::set_clock`.
  - Call `sync_virtual_cursor_to_native_focus` on non-protected web `focus_changed`; keep wait slice `40 ms` while `rt.speech().is_busy()` as safety belt alongside `MacAvSpeechSink::set_wake`.
- **Windows (`crates/allaloud`, `crates/allaloud-windows`, `crates/allaloud-setup`)**:
  - Live chords: `Ctrl+Alt+PageUp` / `Ctrl+Alt+PageDown` (faster/slower rate), `Insert+F12` (time/date), `Insert+Ctrl+I` (page summary); sync fresh `observe_live_interactive_focus` before `needs_text` reading chords (`Insert+Up`, `Insert+Shift+Down`, `Insert+Down`, `Insert+Numpad5`); wire `allaloud_windows::clock::WindowsClock`; call `sync_virtual_cursor_to_native_focus` on non-protected web `focus_changed`.
  - `crates/allaloud-setup/build.rs`: also emit `cargo:rustc-link-arg-tests=/MANIFEST:EMBED`, `/MANIFESTINPUT:<manifest>`, `/MANIFESTUAC:NO` on Windows MSVC.
  - `crates/allaloud-windows/src/xa11y_subscription_tests.rs`: increase cold-start deadline to 30 seconds and capture stderr on failure.
