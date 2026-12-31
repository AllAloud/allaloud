# desktop-productivity-and-beta-reliability Specification

## Purpose
Defines native desktop control semantics, privacy-safe clipboard cues, IME composition boundaries, fail-open Pause/Resume, and isolated upgrade/recovery rehearsals for AllAloud.

## Requirements

### Requirement: Rich Native Desktop Control Semantics
AllAloud SHALL accurately classify and announce everyday native desktop controls on macOS and Windows without misclassifying ordinary controls as protected or dropping control state.

#### Scenario: Standard AppKit combo box, tab, mixed checkbox, tree level, and disabled control
- **WHEN** focus moves onto an ordinary AppKit `NSComboBox`, `NSTabView` tab (`AXTabButton`), indeterminate/mixed `NSButton` checkbox, `NSOutlineView` row with `AXDisclosureLevel`, or disabled control
- **THEN** `NSComboBox` is admitted as an ordinary `ComboBox` (not falsely classified as `Protected`), `AXTabButton` is mapped to `Tab`, mixed checkbox state is preserved as `Mixed`, outline depth and bounded set position are populated, and disabled controls announce their disabled state.

#### Scenario: Modal sheet, dialog, and context menu focus restoration
- **WHEN** a native modal sheet, dialog, or context menu opens and is later dismissed
- **THEN** AllAloud announces the modal/menu entry, suppresses stale announcements from disappeared elements, and cleanly announces restored focus on the underlying window control.

### Requirement: Privacy-Safe Clipboard Feedback and IME Composition Boundaries
AllAloud SHALL confirm ordinary clipboard/edit actions without reading clipboard data and SHALL suppress garbled pre-edit speech during active IME composition.

#### Scenario: Pass-through clipboard shortcuts on ordinary vs protected controls
- **WHEN** the user presses `Cmd+C`/`X`/`V`/`A`/`Z` (macOS) or `Ctrl+C`/`X`/`V`/`A`/`Z` (Windows)
- **THEN** the keystroke ALWAYS passes through unconsumed to the application; on an ordinary non-protected control AllAloud speaks a concise localized (`EN`/`HE`/`RU`) confirmation without inspecting clipboard contents; on a protected/password control AllAloud remains strictly silent.

#### Scenario: Active IME composition suppresses pre-edit echo
- **WHEN** an editable control reports active IME composition (e.g. macOS `AXMarkedTextRange` length > 0 or runtime composition state)
- **THEN** AllAloud suppresses intermediate pre-edit character/caret diff speech and resumes normal reading once composition commits.

### Requirement: Pause/Resume Reading and Hung-Provider/Stuck-Key Recovery
AllAloud SHALL allow immediate Pause/Resume without ending the session and SHALL fail open cleanly if a provider stalls or focus/elements disappear.

#### Scenario: Pause and resume toggle fails open on keyboard interception
- **WHEN** the user triggers Pause (`Ctrl+Shift+Cmd+P` on macOS, `Insert+Shift+P` on Windows)
- **THEN** active speech and Say All stop immediately, keyboard interception revokes to fail-open, AllAloud speaks `"AllAloud paused"` (localized EN/HE/RU), and ordinary desktop keys pass straight through until Resume is triggered or Emergency Stop terminates the session.

### Requirement: End-to-End Native Desktop Qualification and Isolated Upgrade Rehearsal
Before closed-beta package refresh, AllAloud SHALL pass automated `--release` native desktop productivity fixtures and isolated install/upgrade/recovery/uninstall rehearsals on macOS Apple Silicon and Windows 11 ARM64.

#### Scenario: Isolated upgrade from preceding preview preserves user settings
- **WHEN** a user upgrades from the preceding `6c11e3d4` portable beta package to the new candidate using an isolated profile directory
- **THEN** saved settings (voice, rate, volume, multilingual preferences) are preserved without clobbering corrupt files, Off-by-default launch holds, binary/bundle verification passes, and clean uninstall leaves zero leftover files in the isolated target.
