## 1. OpenSpec & Baseline Verification
- [x] 1.1 Verify branch `integration/xa11y-upstream` at `e688fdf4` (`8b5ff334` executable), Mac disk >= 10 GiB, crates.io `xa11y` = `0.17.2`, and audit `admit-multilingual-speech-routing` (ML-01–09, Tasks 2.2–3.1) and `qualify-linux-native-foundation`.
- [x] 1.2 Strictly validate `complete-multilingual-and-cross-platform-parity` with `openspec validate --all --strict`.

## 2. Multilingual Say All Coordinate Tracking, Pause/Resume & Navigation
- [x] 2.1 Upgrade `SayAllCursor` in `crates/allaloud-runtime/src/native_reader.rs` with bounded `SayAllEntry { text, buffer_offset, line_index }` (`MAX_SAY_ALL_LINES = 512`), `VirtualCursor` offset advancement on verified completion callbacks, `pause_say_all()` / `resume_say_all()`, `skip_say_all(forward)`, and stale-callback refusal.
- [x] 2.2 Add comprehensive multilingual routing & Say All regression tests (EN/HE/RU mixed paragraphs, numbers, punctuation, bidi marks, combining marks, per-language rate/volume, missing local voice fallback, `Off` exact bypass, audio-device change recovery, corrupt settings, protected silence).

## 3. Everyday Document Reading, Spell/Phonetic & Editing Hardening
- [x] 3.1 Verify and harden character, word, line, paragraph, selection, double-press spell/phonetic reading (no false `semantic_dedup` suppression), large-document bounded streaming, rapid focus changes, and Unicode combining marks across `allaloud-core` and `allaloud-runtime`.

## 4. Linux GTK 4 / AT-SPI2 Shared Productivity Parity
- [x] 4.1 Add pre-read-private AT-SPI2 semantic table metadata (`Table`/`TableCell`) and bounded AOM document snapshot support in `crates/allaloud-linux/src/atspi_bus.rs`.
- [x] 4.2 Wire `LinuxClock`, `WebToolDialogHost` (Elements List + Virtual Find over GTK 4 `AllAloudUI`), Pause/Resume, privacy-safe clipboard cues, live rate sync, Time/Date, and Page Summary in `crates/allaloud/src/linux_control.rs` and update Linux EN/HE/RU Command Reference (`l10n.rs`, `LINUX-BETA-READ-ME-FIRST.txt`).
- [x] 4.3 Extend `crates/allaloud-linux/src/bin/linux-lab.rs` and `tests/linux/run-linux-qualification.sh` to verify Linux Elements List, Virtual Find, semantic tables, Pause/Resume, clipboard privacy, Say All cursor advancement, and EN/HE/RU SSIP routing under Xvfb without weakening Wayland fail-open or Orca coexistence.

## 5. Full Cross-Platform Qualification, Packages & Handoff
- [x] 5.1 Run strict fmt, 0-warning Clippy (macOS + Windows), structural ratchets, `check-xa11y-registry.py`, `corpus/` zero-diff, `--release` native macOS & Windows 11 ARM64 VM labs (including matched before/after benchmarks vs `8b5ff334`), and full 7/7 green hosted CI (including Linux x64/ARM64 Xvfb).
- [x] 5.2 Stage and verify refreshed `--release` packages (retaining `6c11e3d4` and `8b5ff334` fallback receipts), update `admit-multilingual-speech-routing` progress notes (without falsely closing human-audible/physical gates), update onboarding/invitation/manifest/handoff/roadmap, and push cleanly to `integration/xa11y-upstream`.
