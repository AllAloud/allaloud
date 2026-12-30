## 1. OpenSpec Baseline
- [x] 1.1 Create and validate OpenSpec change `polish-everyday-live-commands-and-reliability` with `openspec validate --all --strict`.

## 2. Shared Runtime Fixes & Live Everyday Commands
- [x] 2.1 Fix `Insert+Shift+Down` (`SaySelectedText`) vs unmodified `Insert+Down` (`SayAll`) chord guard and scope `start_say_all` strictly by `AppMode` in `crates/allaloud-runtime/src/native_reader.rs`.
- [x] 2.2 Implement `sync_virtual_cursor_to_native_focus`, automatic `device_epoch()` change detection in `poll_environment()`, `adjust_speech_rate`, `set_clock` + `announce_time_or_date`, and `announce_page_summary` in `NativeReaderRuntime` with full unit & regression tests.

## 3. macOS & Windows Live Wiring and Build/CI Reliability
- [x] 3.1 Wire new macOS commands (`RateFaster`/`RateSlower`, `TimeOrDate`, `PageSummary`), macOS local system clock, web virtual-cursor focus sync, and `speech().is_busy()` wait guard in `allaloud-macos` and `allaloud-macos-ui`.
- [x] 3.2 Wire Windows `WindowsClock`, synchronous `TextContext` refresh before text-reading chords, web virtual-cursor focus sync, and live chords (`Ctrl+Alt+PageUp/PageDown`, `Insert+F12`, `Insert+Ctrl+I`) in `crates/allaloud/src/settings_preview.rs` and `crates/allaloud-windows`.
- [x] 3.3 Embed `asInvoker` manifest on MSVC test binaries in `crates/allaloud-setup/build.rs` and raise `xa11y_subscription_tests` cold-start deadline to 30 seconds with stderr diagnostics.

## 4. Verification, Docs & Refreshed Closed-Beta Packages
- [x] 4.1 Update in-app Command Reference, `READ-ME-FIRST.txt`, `closed-beta-onboarding-guide.{md,txt,html}`, and run full local gates + macOS Apple Silicon & Windows 11 ARM64 VM `--release` verification (including non-elevated `cargo test -p allaloud-setup`).
- [x] 4.2 Push to `integration/xa11y-upstream`, verify full **7/7 green** hosted CI, download/verify refreshed `--release` packages into `dist/`, and update `closed-beta-invitation-email.md`, `handoff.md`, and `roadmap.md`.
