# Proposal: Production-Quality Multilingual Reading and Cross-Platform Productivity Parity

## Why
Candidate `8b5ff334` (CI `52844535920`, 7/7 green) qualified macOS Apple Silicon and Windows ARM64/x64 desktop and web navigation, while leaving three concrete engineering gaps toward production-quality multilingual reading and cross-platform parity:
1. **Multilingual Say All coordinate tracking, pause/resume & navigation (`admit-multilingual-speech-routing` Tasks 2.2–2.3)**: `SayAllCursor` currently queues plain `VecDeque<String>` lines without source buffer offsets, does not advance `VirtualCursor.offset` as lines complete (leaving the cursor stranded at the start offset on interrupt), has no Say All pause/resume or line skip-forward/backward, and lacks an explicit upper bound on queued lines for huge documents.
2. **Everyday document reading, spell/phonetic, and Unicode/bidi editing verification**: Double-press character/word spelling and phonetic reading must work reliably through `NativeReaderRuntime` without being suppressed by `semantic_dedup`, and large/malformed/combining-mark/EN-HE-RU documents must stream boundedly across dynamic edits and rapid focus switches.
3. **Linux productivity parity (`qualify-linux-native-foundation`)**: Linux Control Center (`crates/allaloud/src/linux_control.rs`) and `allaloud-linux` currently lack `LinuxClock` attachment, `WebToolDialogHost` (Elements List + Virtual Find over GTK 4 `AllAloudUI`), Pause/Resume, privacy-safe pass-through clipboard cues, live speech-rate sync, Time/Date, Page Summary, AT-SPI2 semantic table metadata (`org.a11y.atspi.Table` / `TableCell`), and Linux Xvfb qualification coverage of those shared features.

## What Changes
- **Shared Runtime (`allaloud-runtime`)**:
  - Upgrade `SayAllCursor` to track `SayAllEntry { text, buffer_offset, line_index }` with bounded queue (`MAX_SAY_ALL_LINES = 512`), exact `VirtualCursor` offset synchronization on verified speech completion callbacks, stale-callback refusal, `pause_say_all()` / `resume_say_all()`, and `skip_say_all(forward: bool)` without introducing any second speech scheduler.
  - Ensure double-press character/word spell & phonetic announcements bypass false `semantic_dedup` suppression and verify mixed EN/HE/RU paragraphs, numbers, punctuation, bidi marks, Unicode combining marks, per-language rate/volume, missing local voice fallback, and exact `Off` preservation.
  - Update Linux `Command Reference` in `l10n.rs` (EN/HE/RU) to match newly wired Linux shortcuts accurately.
- **Linux Shared Parity (`allaloud-linux`, `allaloud/src/linux_control.rs`, `tests/linux/`)**:
  - Add bounded pre-read-private AT-SPI2 table cell metadata (`row_index`, `col_index`, `row_span`, `col_span`, `row_count`, `col_count`) and bounded document AOM extraction in `allaloud-linux/src/atspi_bus.rs`.
  - Wire `LinuxClock`, `WebToolDialogHost` (Elements List `SR+F7/F6/F5`, Virtual Find `SR+Ctrl+F`/`SR+F3`/`Shift+F3`), Pause/Resume (`SR+Shift+P`), privacy-safe clipboard cues (`Ctrl+C/X/V/A/Z`), live rate sync (`Ctrl+Alt+PageUp/PageDown`), Time/Date (`SR+F12`), Page Summary (`SR+Ctrl+I`), and semantic table chords into `crates/allaloud/src/linux_control.rs` via the existing GTK 4 `AllAloudUI` multi-dialog protocol (`ToUi`/`FromUi`).
  - Keep Wayland strictly fail-closed for global reader capture and fail-open for ordinary input; never bypass compositor consent or disable Orca.
  - Extend `linux-lab` and `tests/linux/run-linux-qualification.sh` to verify Linux Elements List, Virtual Find, semantic tables, Pause/Resume, clipboard privacy, Say All mark tracking, and multilingual EN/HE/RU SSIP routing in hosted Ubuntu 24.04 x64/ARM64 Xvfb CI.
- **Verification & Receipts**:
  - Verify `--release` macOS Apple Silicon, Windows 11 ARM64 VM, and hosted Linux x64/ARM64 Xvfb + 7/7 green CI, compare matched workloads against `8b5ff334`, refresh portable `--release` packages (retaining `dist/closed-beta-6c11e3d4/` and `dist/closed-beta-8b5ff334/` receipts), and keep all human-audible, physical Windows x64, real Safari, physical Linux/Wayland/Orca, signing, and publication gates explicitly open.

## Impact
- Affected crates: `allaloud-runtime`, `allaloud-linux`, `allaloud`, `allaloud-macos` (tests/labs), `allaloud-windows` (tests/labs).
- Preserves unmodified crates.io `xa11y* = 0.17.2` (ADR 001), zero `corpus/` diff, exact Windows structural ratchets, and >= 10 GiB free Mac disk headroom.
