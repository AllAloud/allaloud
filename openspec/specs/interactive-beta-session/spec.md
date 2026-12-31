# interactive-beta-session Specification

## Purpose
Defines the interactive private-beta session lifecycle on macOS and Windows: Off-by-default launch, Test Voice, continuous sessions, native menus, text-editor reading/typing echo, and fail-open keyboard safety.

## Requirements

### Requirement: Interactive Session Voice Feedback, Test Voice, and Continuous Default
The Control Center MUST start strictly Off by default, MUST offer an explicit **Test Voice** action that speaks a short local sample using the selected offline voice/rate/volume without activating global hooks, MUST expose **Typing Echo** (`Off`, `Characters`, `Words`, `Characters and words`), MUST default the live Control Center session limit to **Continuous (until Stop)** while retaining bounded test durations, and MUST announce session start (`"AllAloud started"`) and stop (`"AllAloud stopped"`) through the single shared speech owner.

#### Scenario: User tests voice and starts a continuous interactive session
- **WHEN** the user opens AllAloud Control Center and clicks **Test Voice**
- **THEN** AllAloud speaks a short sample with the selected verified local voice, rate, and volume without starting a reading session or installing any keyboard hook
- **WHEN** the user clicks **Start AllAloud Session** with default settings
- **THEN** the session starts in Continuous mode (no premature 15-second auto-stop) and immediately announces `"AllAloud started"`.

### Requirement: Live Menu, Application, and Text-Editor Navigation Announcements
When an interactive session is active on macOS or Windows, AllAloud MUST announce menu bar and popup menu items (including submenus, checked/disabled states, Windows Start Menu / Taskbar, macOS Apple/app menus / Spotlight / Finder), window/application switches, ordinary controls, and text-editor work (TextEdit on macOS, Notepad on Windows) including typing echo, character/word/line caret navigation, selection changes, and Backspace/Delete feedback.

#### Scenario: Navigating menus, opening a text editor, and editing text by ear
- **WHEN** an active AllAloud session follows the user navigating OS/application menus and opening a text editor (TextEdit on macOS or Notepad on Windows)
- **THEN** every menu item, window switch, and editable control is announced via the single native speech pipeline
- **AND** typing ordinary text echoes characters/words per `typing_echo`, Left/Right arrows announce characters, Up/Down arrows announce lines, Option/Ctrl+arrows announce words, Shift+arrows announce selection, and Backspace/Delete announce deleted characters.

### Requirement: Pre-Read Privacy and Fail-Open Keyboard Interception in Live Interactive Sessions
Live keyboard hooks (`CGEventTap` on macOS, `WH_KEYBOARD_LL` on Windows) MUST ONLY run while a session is explicitly active, MUST pass through all ordinary typing, arrows, OS/app shortcuts, and `Control` (while interrupting speech on `Control`), MUST never read password values or echo keystrokes on password/secure-input/secure-desktop surfaces, and MUST support independent lock-free Emergency Stop from both the Control Center and a global emergency hotkey.

#### Scenario: Password focus and emergency stop restore fail-open immediately
- **WHEN** focus enters a password field, macOS Secure Input, or Windows secure desktop during an active session
- **THEN** AllAloud immediately revokes keyboard interception fail-open, emits zero typing echo, and never queries protected text or values
- **WHEN** the user activates Emergency Stop via the Control Center button or emergency hotkey
- **THEN** speech is cancelled and ordinary keyboard input is restored fail-open within bounded time even if the runtime worker is blocked.
