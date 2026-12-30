# Change: Qualify Everyday Interactive Screen Reader Beta (Native Navigation, Object Review, Web Access & Reliability)

## Why

The `enable-interactive-macos-windows-beta` milestone established opt-in Control Centers, Test Voice, Continuous sessions, native menu reading, TextEdit/Notepad caret feedback, and initial fail-open keyboard hooks on macOS Apple Silicon and Windows x64/ARM64. However, a deep runtime and native-adapter audit identified critical real-world defects and missing capabilities blocking everyday screen-reader usability:

1. **Keyboard & Focus Interaction Gaps**:
   - On macOS, `TapPolicy::handle` silently dropped non-chord keycodes other than 6 arrow/delete codes, breaking typing echo for most printable letters and dropping `Home`/`End`/`PageUp`/`PageDown`/`Return` passive edits; additionally, `ScopedEventTap` ran synchronous Mach IPC (`live_focus_identity`) on every pass-through keystroke.
   - On Windows, `WH_KEYBOARD_LL` dropped chords whenever `GetGUIThreadInfo` returned a null child `hwndFocus` (Start Menu, Edge/Chrome, XAML menus), did not suppress bare `Insert`/`CapsLock` modifiers cleanly during admitted chords, and did not wire web browse-mode key interception.
   - On both platforms, bare `Control` cancelled active speech without explicitly clearing `SayAllCursor`, and both runtime worker loops polled native AX/UIA at 50 Hz (every 20 ms) even when idle instead of waking event-driven on `AXObserver` / `SetWinEventHook` / keyboard signals.
2. **No Shared Object / Review Cursor Navigation**:
   - `okur-core` and `okur-runtime` had no platform-independent hierarchical object review cursor (`parent`, `first_child`, `next_sibling`, `prev_sibling`, `next_object`, `prev_object`, announce current object, deliberate semantic activation) cleanly separated from system focus with stale-handle recovery.
3. **Browser Accessibility Not Wired in Live Control Center Sessions**:
   - Neither `MacLiveRuntimeControl` nor `WindowsLiveRuntimeControl` loaded bounded web document trees, switched coherently between Browse mode and Forms mode, activated web controls via semantic AX/UIA actions, or routed ARIA live regions and modal dialog transitions through the single shared runtime.
4. **Control Center Usability & Win32 Layout Defect**:
   - In `okur-ui/src/template.rs`, `form_layout` placed all 9 Control Center buttons into a single 280-DLU bottom row, pushing 5 session-control buttons to negative X coordinates off-screen and clipping labels. Both Control Centers also lacked a concise in-app Command Reference and carried excessive boilerplate explanatory notes.

## What Changes

- **Shared Runtime (`okur-runtime`)**:
  - Add platform-independent `object_review` module (`ReviewObjectId`, `ReviewObject`, `ReviewMove`, `ReviewError`, `ObjectReviewPort`, `ObjectReviewCursor`) integrated into `NativeReaderRuntime` with pre-read privacy enforcement, bounded single-step traversal, focus separation, stale-handle recovery, and semantic activation.
  - Add `interrupt_speech()` (cancelling both `SayAllCursor` and `MultilingualSpeechPipeline`), `handle_native_live_region()` (deduplicated, politeness-aware assertive/polite announcements), live web Browse/Forms state helpers, automatic bounded speech-sink recovery on transient submit/provider faults, and content-free end-to-end latency/call-count metrics.
  - Streamline `CanonicalSettingsController` for concise blind/low-vision workflow: clear status/readiness at top, immediate Re-check / Test Voice / Start / Stop / Emergency Stop / Command Reference controls in predictable tab order, and platform-accurate shortcut guidance.
- **macOS Native Adapter & Control Center (`okur-macos`, `okur-macos-ui`)**:
  - Fix `TapPolicy` and `ScopedEventTap` so all ordinary typing and edit/paragraph keys pass through with zero synchronous AX IPC on pass-through keys while typing echo, editing announcements, object-review chords, and web browse commands work reliably and fail open.
  - Implement bounded pre-read-private AX object review (`parent`/`first_child`/`next_sibling`/`prev_sibling`/`next_object`/`prev_object`/`AXPress` activation) and enhanced `AXWebArea` capture (Safari & Chromium `AXManualAccessibility`, live regions, dialogs, DOM ids, links/headings/buttons/forms/tables/landmarks, semantic `AXPress`/`AXFocused`).
  - Convert `MacLiveRuntimeControl` to event-driven `Condvar` wakeups driven by `AXObserver`, `CGEventTap`, commands, and speech callbacks (with bounded slow idle heartbeat), dramatically reducing idle AX calls and event-to-speech latency.
- **Windows Native Adapter, Keyboard Hook & Control Center (`okur-windows`, `okur`, `okur-ui`)**:
  - Fix `WH_KEYBOARD_LL` focus-handle handling for single-HWND/XAML/browser surfaces while preserving strict fail-open password/cross-window safety; add clean Browse-mode & Object-Review key handling.
  - Implement bounded pre-read-private UIA object review & activation in `scoped_reader.rs` (zero new `IUIAutomation` call sites, preserving `.agents/structure-baseline.json`), add `EVENT_OBJECT_LIVEREGIONCHANGED` (`0x8019`) to zero-value WinEvents, and wire live Edge/Chromium document browsing, Forms/Browse transitions, live regions, dialogs, and semantic activation into `WindowsLiveRuntimeControl`.
  - Convert `WindowsLiveRuntimeControl` to event-driven wakeups driven by zero-value WinEvents, keyboard signals, and commands.
  - Fix `okur-ui/src/template.rs` `form_layout` so inline action buttons lay out cleanly inside their section groups with readable widths and compact height while only footer buttons sit at the bottom row; audit and safely replace user-visible legacy Okur fallback titles/help text without breaking corpus parity or internal crate/IPC boundaries.
- **Deterministic Web & Native Verification + Release Qualification**:
  - Add owned offline `tests/fixtures/web-interactive-beta-fixture.html` covering headings, links, landmarks, buttons, toggle buttons, forms, tables, lists, nested controls, password canaries, polite/assertive live regions, modal dialogs with focus restoration, and dynamic element removal.
  - Qualify on actual macOS Apple Silicon (AppKit fixture, TextEdit, Safari, Google Chrome) and authorized Windows 11 ARM64 Parallels VM (WinForms fixture, Notepad, Microsoft Edge), plus hosted CI across Windows x64, Windows ARM64, macOS ARM64, and Linux x64/ARM64 Xvfb.

## Impact

- Affected crates: `okur-runtime`, `okur-macos`, `okur-macos-ui`, `okur-windows`, `okur-ui`, `okur`, plus `tests/fixtures/` and `tests/packaging/`.
- Preserves published unmodified crates.io `xa11y* = 0.17.2` (ADR 001), pending upstream PR #799 without depending on it, exact `.agents/structure-baseline.json` ratchets (`uia_outside_xa11y == 249`, `uia_relocated_bridge == 24`, `platform_cfg_sites == 1`, `neutral_platform_cfg == 0`), Linux X11 qualification, strict Off-by-default launch, fail-open keyboard safety, pre-read privacy, and unresolved physical human acceptance gates.
