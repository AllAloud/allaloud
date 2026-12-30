## 1. OpenSpec & Fixtures
- [x] 1.1 Create strict OpenSpec change `qualify-everyday-screen-reader-beta` and validate with `openspec validate --all --strict`.
- [x] 1.2 Add owned deterministic offline web fixture `tests/fixtures/web-interactive-beta-fixture.html` (landmarks, headings, links, buttons, toggle button, forms, password canary, lists, tables, nested controls, polite & assertive live regions, modal dialog with focus restoration, dynamic removal, multilingual EN/HE/RU text).

## 2. Shared Runtime: Object Review, Live Regions, Keyboard Contract & Speech Recovery
- [x] 2.1 Implement platform-independent `crates/okur-runtime/src/object_review.rs` (`ReviewObjectId`, `ReviewObject`, `ReviewMove`, `ReviewError`, `ObjectReviewPort`, `ObjectReviewCursor`) with pre-read privacy enforcement, focus separation, and stale-handle recovery.
- [x] 2.2 Integrate `ObjectReviewCursor`, `interrupt_speech()`, `handle_native_live_region()`, web Browse/Forms/node-activation helpers, bounded single-retry speech sink recovery, and latency/call-count metrics into `NativeReaderRuntime` with comprehensive unit tests (including negative controls for lost announcements, stale handles, and password silence).

## 3. macOS Native Navigation, Object Review, Browser Access & Event-Driven Loop
- [x] 3.1 Fix `TapPolicy` and `ScopedEventTap` (`okur-macos`): restore full pass-through typing echo & edit/paragraph keys without synchronous AX IPC on pass-through keys; add object-review chords, help/toggle chords, and expanded `BrowseCommand` navigation.
- [x] 3.2 Implement bounded pre-read-private AX object review (`aa_macos_review_step`, `aa_macos_review_activate`) and enhanced `AXWebArea` tree/focus/live-region/Chromium `AXManualAccessibility` support in `reader_native.m` / `reader_native.rs` / `web_tree.rs`.
- [x] 3.3 Upgrade `MacLiveRuntimeControl` (`okur-macos-ui`) to event-driven `Condvar` wakeups, live object review, live Safari/Chromium web browsing (Browse/Forms, live regions, dialogs, semantic `AXPress`/`AXFocused`), and full `Control` interrupt + speech recovery.

## 4. Windows Native Navigation, Object Review, Browser Access & Control Center Layout
- [x] 4.1 Fix `WH_KEYBOARD_LL` (`okur-windows/src/hook/windows.rs`) single-HWND/browser focus-gate handling while preserving strict fail-open password safety; add `EVENT_OBJECT_LIVEREGIONCHANGED` (`0x8019`) to zero-value WinEvents.
- [x] 4.2 Implement bounded pre-read-private UIA object review & semantic activation and `in_document` + web focus/live-region helpers in `okur-windows/src/scoped_reader.rs` (zero new `IUIAutomation` call sites, preserving `.agents/structure-baseline.json`).
- [x] 4.3 Upgrade `WindowsLiveRuntimeControl` (`crates/okur/src/settings_preview.rs`) to event-driven `Condvar` wakeups, live object review, live Edge/Chromium web browsing (Browse/Forms, live regions, dialogs, semantic UIA activation), and `Control` interrupt + speech recovery.
- [x] 4.4 Fix Win32 `form_layout` in `crates/okur-ui/src/template.rs` so inline section buttons lay out cleanly in positive on-screen rows within their groups and only footer buttons sit at the bottom, with unit tests asserting zero negative/clipped coordinates.

## 5. Control Center UX, Accessible Command Reference & Safe Branding Audit
- [x] 5.1 Streamline `CanonicalSettingsController` (`okur-runtime/src/settings_controller.rs`) for clear, concise blind/low-vision onboarding, add an accessible in-app Command Reference control (`runtime.command_reference`), refine `appkit.m` high-contrast typography, and update macOS/Windows headless accessibility audits.
- [x] 5.2 Safely remove user-visible legacy Okur fallback titles/messages (`okur-ui`, `okur-macos-ui`, `okur` CLI help, beta READMEs) while documenting the retained internal crate/binary/IPC and parity-locked `.ftl` boundaries.

## 6. Autonomous Native Verification, Performance & Upstream Assessment
- [x] 6.1 Run real native macOS verification (`--release`) against owned AppKit fixture, TextEdit/editable text, Safari, and Google Chrome (menus, editing, object review, web browse/forms, live regions, modal dialog, password canary zero-leak, emergency stop).
- [x] 6.2 Run real native Windows 11 ARM64 Parallels VM verification (`--release`) including structure/source/layer checks, owned WinForms fixture, Notepad/edit, Microsoft Edge web fixture, Win32 Control Center headless/geometry audit, OneCore/SAPI 5 isolated speech, and object review.
- [x] 6.3 Capture before/after `--release` performance measurements (median/p95 latencies, native AX/UIA call counts, CPU, RSS) and document generic `xa11y` upstream contribution candidates without submitting unsolicited external PRs.

## 7. Full Qualification, CI & Handoff
- [x] 7.1 Run `openspec validate --all --strict`, `check-xa11y-registry.py`, `cargo fmt --all --check`, strict all-target Clippy, workspace/platform tests, and full 7-job hosted CI (Windows x64/ARM64 `--release`, macOS ARM64 `--release`, Linux x64/ARM64 Xvfb, replay, integrity).
- [x] 7.2 Build/verify `--release` private-beta packages with checksums, record CI artifact links and digests, and update `docs/allaloud/handoff.md` and `docs/allaloud/roadmap.md`.
