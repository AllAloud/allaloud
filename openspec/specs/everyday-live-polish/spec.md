# everyday-live-polish Specification

## Purpose
Defines live everyday command scoping (Say Selection vs Say All), web Tab cursor synchronization, automatic audio-device recovery, live rate/time/date/page-summary commands, and non-elevated Windows setup tests.

## Requirements

### Requirement: Distinct Say Selection and Mode-Scoped Say All
`NativeReaderRuntime` SHALL NOT intercept modified `Insert+Shift+Down` as Say All and SHALL scope Say All content to the active mode (`VirtualBuffer` in web documents, `last_native_text` in native controls).

#### Scenario: Say Selection speaks selected text instead of launching Say All
- **WHEN** a user presses `Insert+Shift+Down` (Windows) or `Ctrl+Shift+Cmd+S` (macOS) with selected text in a native editor
- **THEN** `NativeReaderRuntime` dispatches `SaySelectedText` through `ScreenReaderEngine`, speaks the selection, and does NOT activate `SayAllCursor`.

#### Scenario: Native editor Say All after web browsing reads native text
- **WHEN** a user leaves a web browser document (`exit_web_document_mode`), focuses a native editor with ordinary text, and invokes Say All
- **THEN** `start_say_all` reads the native editor text from the caret forward and never speaks stale web-buffer lines.

### Requirement: Web Focus Virtual-Cursor Sync and Live Audio-Device Recovery
`NativeReaderRuntime` SHALL synchronize `VirtualCursor` to verified non-protected native browser focus changes and automatically recover when the platform speech sink reports a default audio-output device epoch change.

#### Scenario: Tabbing to a web button keeps Browse cursor aligned
- **WHEN** a user in Browse mode moves native browser focus to a non-protected control identified by native element hash, UIA runtime ID, or role+name
- **THEN** `sync_virtual_cursor_to_native_focus` moves `VirtualCursor` to that element's buffer offset without ever reading or targeting password controls.

#### Scenario: Audio output device change triggers automatic recovery
- **WHEN** `SpeechSink::device_epoch()` increments during an active session (e.g., headphones connected or disconnected)
- **THEN** `poll_environment()` cancels stale Say All and invokes `on_audio_device_change()` automatically.

### Requirement: Everyday Live Commands (Speech Rate, Time/Date, Page Summary)
The shared runtime and macOS/Windows live Control Centers SHALL support live speech-rate adjustment, local time/date announcement, and non-sensitive web page structure summary, and non-elevated Windows test targets for `allaloud-setup` SHALL run without UAC elevation.

#### Scenario: Live rate adjustment, time/date, and page summary operate without leaving the active app
- **WHEN** a user invokes live speech-rate faster/slower, time/date (single/double press), or web page summary shortcuts during an active session
- **THEN** AllAloud applies clamped rate changes immediately to the single speech pipeline, speaks formatted local time or date, or speaks non-sensitive page structure counts while preserving fail-open safety and password silence.
