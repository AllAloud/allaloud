## 1. Baseline Preservation & OpenSpec Validation
- [x] 1.1 Preserve candidate `4fb19771c35a4c6fba4cbcc6f32c93863b10fe7e`, rerun infrastructure-cancelled CI jobs in `52834381505`, confirm disk headroom >= 10 GiB, and confirm crates.io `xa11y` remains `0.17.2`.
- [x] 1.2 Validate OpenSpec change `harden-desktop-productivity-and-beta-reliability` strictly with `openspec validate --all --strict`.

## 2. Shared Runtime: Pause/Resume, Privacy-Safe Clipboard Cues, IME Guard & EN/HE/RU
- [x] 2.1 Add `ClipboardAction`, `announce_clipboard_action` (zero clipboard read, protected silent), `toggle_pause_reading`/`is_paused`, and `set_ime_composing` to `NativeReaderRuntime` (`crates/allaloud-runtime/src/native_reader.rs`) plus EN/HE/RU localization in `crates/allaloud-runtime/src/l10n.rs` and unit/negative-control tests.
- [x] 2.2 Update `CanonicalSettingsController::command_reference_text` (`crates/allaloud-runtime/src/settings_controller.rs`) to document Pause/Resume and pass-through clipboard feedback consistently across macOS and Windows.

## 3. macOS & Windows Native Control Semantics and Keyboard/Focus Hardening
- [x] 3.1 Fix macOS `aar_element_is_protected` (`AXComboBox` false positive), extract tri-state `checked` (mixed), `AXTabButton` -> `Tab`, `AXPopUpButton` -> `ComboBox`, `AXOutline`/`AXOutlineRow` `AXDisclosureLevel`, bounded `pos_in_set`/`size_of_set`, `AXSheet`/`AXDialog` context, and `AXMarkedTextRange` (`ime_composing`) in `crates/allaloud-macos/src/{reader_native.m, reader_native.rs}`.
- [x] 3.2 Wire macOS `TogglePause` (`Ctrl+Shift+Cmd+M`), non-consuming pass-through clipboard announcements (`Cmd+C/X/V/A/Z`), IME composition suppression, and focus/pause latch clearing in `crates/allaloud-macos/src/{commands.rs, tap_policy.rs}` and `crates/allaloud-macos-ui/src/live_runtime.rs`.
- [x] 3.3 Wire Windows `TogglePause` (`Insert/CapsLock+Shift+P`), non-consuming pass-through clipboard announcements (`Ctrl+C/X/V/A/Z` on ordinary non-protected targets only), and focus/pause latch clearing in `crates/allaloud/src/settings_preview.rs`, plus fix `WindowsObjectReviewAdapter` Win32 `ComboBox` / MSAA-fragment fallback `RuntimeId` handling preserving exact UIA ratchets (`uia_outside_xa11y == 249`, `uia_relocated_bridge == 24`).

## 4. End-to-End Native Desktop Productivity Fixtures & Disposable Real-App Smoke
- [x] 4.1 Expand `tests/macos/BetaLabFixture.m` and `crates/allaloud-macos/src/bin/macos-lab.rs` with full owned AppKit desktop productivity scenarios (combo box, mixed checkbox, tabs, radio buttons, disabled button, search field, multiline EN/HE/RU text, clipboard cue, password canary, stale recovery, pause/resume, emergency stop) and run `--release` measurements.
- [x] 4.2 Expand `crates/allaloud-windows/src/native_lab_tests.rs` with full owned WinForms desktop productivity scenarios + narrow disposable real-app smoke (Notepad temp file in dedicated Windows 11 ARM64 VM) and run `--release` measurements.

## 5. Isolated Install, Upgrade (`6c11e3d4` -> New), Recovery & Uninstall Rehearsal
- [x] 5.1 Run isolated macOS install -> settings save -> upgrade from `6c11e3d4` -> relaunch -> uninstall rehearsal (never touching real TCC or user profile).
- [x] 5.2 Run isolated Windows 11 ARM64 VM non-elevated install/portable -> settings save -> upgrade from `6c11e3d4` -> rollback/recovery -> clean uninstall rehearsal.

## 6. Full Qualification, Refreshed Packages & Final Handoff
- [x] 6.1 Run strict OpenSpec, `cargo fmt --all --check`, 0-warning Clippy (macOS + Windows), structural ratchets, full workspace tests, `check-xa11y-registry.py`, `git diff --exit-code origin/main..HEAD -- corpus`, and 7/7 green hosted CI on the exact final candidate.
- [x] 6.2 Stage and verify refreshed `--release` packages (macOS ARM64, Windows ARM64, Windows x64) retaining `dist/closed-beta-6c11e3d4/` as fallback, selectively archive completed OpenSpec changes, write private distribution manifest, update onboarding/invitation/handoff/roadmap, and push cleanly to `integration/xa11y-upstream`.
