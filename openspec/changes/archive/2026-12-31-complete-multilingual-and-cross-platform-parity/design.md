# Design: Production-Quality Multilingual Reading and Cross-Platform Productivity Parity

## 1. Bounded Say All Coordinate Tracking, Pause/Resume & Navigation (`allaloud-runtime`)
- Replace `SayAllCursor.lines: VecDeque<String>` with `SayAllEntry { text: String, buffer_offset: Option<usize>, line_index: Option<usize> }` capped at `MAX_SAY_ALL_LINES = 512` (so multi-thousand-line documents stream cleanly without unbounded memory).
- Track `current_entry: Option<SayAllEntry>`, `history: VecDeque<SayAllEntry>` (bounded to 64 entries for instant `skip_say_all(false)` backward navigation), and `paused: bool`.
- When `start_say_all` runs in `AppMode::VirtualBuffer`, capture `(line_text, Some(line.start_offset), Some(line_idx))` for each non-empty line starting at the current cursor offset.
- When `on_speech_callback` receives a verified `CallbackOutcome::UtteranceCompleted` matching the active `(app_epoch, doc_epoch, output_epoch)`:
  - Advance `self.engine.cursor.offset` to the completed/next entry's `buffer_offset` (keeping `VirtualCursor` synchronized with spoken progress so interrupting mid-document leaves the user right where speech stopped!).
  - Refuse any stale callback from prior epochs/generations (never advancing cursor or resuming cancelled/paused Say All).
- Add `pause_say_all()`, `resume_say_all()`, and `skip_say_all(forward: bool)` on `NativeReaderRuntime`, all through the single `MultilingualSpeechPipeline` speech owner (zero duplicate schedulers).

## 2. Everyday Document Reading, Spell/Phonetic & Multilingual Fidelity
- Ensure repeated key commands (`KeyCommandOutcome`) with distinct `caret_witness` or `PressCount` (double-press Character/Word spelling and triple-press phonetic reading) pass through `ScreenReaderEngine` without false `semantic_dedup` suppression.
- Add comprehensive deterministic & native tests exercising mixed EN/HE/RU paragraphs, numbers, punctuation, bidi marks, Unicode combining marks (`e\u{0301}`), emoji (`😀`), per-language rate/volume readback, missing local voice fallback, `Off` mode exact bypass, corrupt settings preservation, and audio-device change recovery.

## 3. Linux Productivity Parity (`allaloud-linux`, `allaloud/src/linux_control.rs`)
- **AT-SPI2 semantic table & document support (`atspi_bus.rs`)**:
  - Query `org.a11y.atspi.TableCell` (`GetRowIndex`, `GetColumnIndex`, `GetRowSpan`, `GetColumnSpan`) and `org.a11y.atspi.Table` (`NRows`, `NColumns`) strictly AFTER pre-read `AtspiSensitivity::Ordinary` classification (never on protected/password nodes).
  - Add bounded pre-read-private `build_aom_document_from_atspi` (capped at 512 nodes, skipping protected text/values) feeding directly into `NativeReaderRuntime::handle_document_tree_sync`.
- **Linux Control Center & Live Runtime (`linux_control.rs`)**:
  - Attach `LinuxClock::new()` via `rt.set_clock(Box::new(LinuxClock::new()))`.
  - Add bidirectional `LinuxUiLoopEvent` (`WorkerToUi(ToUi)`, `LiveVoiceRate(VoiceSettings)`) and `WorkerCommand::ToolUiEvent(FromUi)` between `LinuxLiveRuntimeControl` and the existing GTK 4 `AllAloudUI` multi-dialog helper (`gtk.rs` already handles `id >= 100` with `SearchBox` and `ListBox`).
  - Route `SR+F7/F6/F5` (Elements List), `SR+Ctrl+F`/`SR+F3`/`Shift+F3` (Virtual Find), `SR+Shift+P` (Pause/Resume), `Ctrl+C/X/V/A/Z` (privacy-safe pass-through clipboard cues), `Ctrl+Alt+PageUp/PageDown` (live rate sync), `SR+F12` (Time/Date), and `SR+Ctrl+I` (Page Summary) cleanly through the shared `NativeReaderRuntime`.
  - Update `linux-lab` & `tests/linux/run-linux-qualification.sh` to verify Linux Elements List, Virtual Find, semantic table navigation, Pause/Resume, clipboard privacy, Say All cursor/mark advancement, and EN/HE/RU SSIP routing under Xvfb.
