# multilingual-and-cross-platform-parity Specification

## Purpose
Defines bounded multilingual Say All coordinate/cursor tracking, pause/resume/skip, double-press spell/phonetic Unicode reading, and Linux X11/GTK 4/AT-SPI2 shared productivity parity without weakening Wayland fail-open or Orca coexistence.

## Requirements

### Requirement: Bounded Multilingual Say All Coordinate Tracking and Control
`NativeReaderRuntime` SHALL execute continuous Say All through the single shared `MultilingualSpeechPipeline` owner with bounded queuing, verified source cursor synchronization, pause/resume, forward/backward line skipping, and strict stale-callback refusal.

#### Scenario: Say All advances virtual cursor on verified completion and refuses stale callbacks
- **WHEN** Say All reads a multi-line multilingual (EN/HE/RU) virtual document and is interrupted or paused mid-document
- **THEN** `VirtualCursor.offset` reflects the last verified spoken line's source offset, stale completion callbacks from cancelled/prior epochs NEVER advance the cursor or resume speech, and resuming continues cleanly from the exact next unread line.

#### Scenario: Mixed EN/HE/RU speech routing preserves per-language rate, fallback, and Off mode
- **WHEN** mixed English, Hebrew, and Russian paragraphs containing numbers, punctuation, bidi marks, and Unicode combining marks are routed in `Auto` or `Off` mode
- **THEN** `Auto` routes each script run to its verified local voice with configured per-language rate/volume and safe local fallback when a voice is unavailable, while `Off` bypasses multilingual routing completely; protected fields remain strictly silent before any read.

### Requirement: Everyday Document Reading, Spell/Phonetic, and Unicode Editing Reliability
AllAloud SHALL deliver reliable character, word, line, paragraph, selection, and double-press spell/phonetic reading across English, Hebrew, Russian, combining marks, and dynamic edits without false deduplication or unbounded memory growth.

#### Scenario: Double-press character/word spelling and combining marks
- **WHEN** the user triggers character or word reading repeatedly (double-press spell / triple-press phonetic) on text containing English, Hebrew, Russian, and Unicode combining marks
- **THEN** distinct press-count announcements are spoken accurately without false `semantic_dedup` suppression and without panics or invalid UTF-8 slicing.

### Requirement: Linux X11 Shared Productivity Parity Without Weakening Wayland/Orca Safety
Linux (`allaloud-linux` + `allaloud/src/linux_control.rs` + GTK 4 `AllAloudUI`) SHALL reuse the shared `NativeReaderRuntime`, `WebToolDialogHost`, `LinuxClock`, and semantic table pipeline for Elements List, Virtual Find, table navigation, Pause/Resume, privacy-safe clipboard cues, live rate sync, Time/Date, and Page Summary on X11 while remaining strictly fail-open on unsupported Wayland sessions and never disabling Orca.

#### Scenario: Linux Xvfb qualification verifies shared productivity parity and pre-read privacy
- **WHEN** the hosted Linux x64/ARM64 Xvfb qualification harness runs against owned GTK 4 and Chrome fixtures
- **THEN** Elements List, Unicode/RTL Virtual Find, semantic table navigation, Pause/Resume, clipboard privacy, Say All cursor advancement, and EN/HE/RU Speech Dispatcher routing pass with zero secret canary leaks while Wayland remains honestly classified as unsupported for global keyboard capture.
