# First Supervised Native Reader Qualification — 2026-12-28

- **Repository / Branch**: `AllAloud/allaloud` / `integration/xa11y-upstream`
- **Qualified baseline prior to qualification fixes**: `bb5fe16fc86b8b4f226abf1c099ab46690d8c09f` (CI run [52232795491](https://github.com/AllAloud/allaloud/actions/runs/52232795491) 5/5 green)
- **Research tip preserved**: `8b8a4d3910a46fa526febac83f17fa7fbbbe0868` (`research/portable-multilingual`, 13 tests passing; automatic multilingual switching NOT claimed)
- **Upstream registry lock**: `xa11y* = 0.17.1` (`Cargo.lock` SHA-256 `f35c9af5560c5bd07c12e93c00d1902c95b6e7b3d49a5a9ff113fff8924620c5`)
- **Environments**:
  - **macOS Apple Silicon**: macOS 27.2.1 (Build `26B131`, `arm64`), Rust `1.99.0`, VoiceOver preserved as independent recovery mechanism.
  - **Windows 11 ARM64 (Parallels Desktop VM)**: Windows 11 `10.0.26300.10251`, `0xAA64`, Session 1 interactive `Default` desktop, Rust `1.99.0-aarch64-pc-windows-msvc`, PowerShell 5.1 (`pwsh` 7 not installed), `okur.exe` SHA-256 `5076dd548fb9a18b4c4dab2b2ee826eca9b0916c4c0840ac37bb3a83bd42eadf`.
  - **Physical Windows x64**: NOT RUN (no physical x64 device available; hosted x64 CI compilation/test/packaging only).

## Defects Uncovered and Fixed During Supervised Qualification

1. **macOS CLI `AVSpeechSynthesizer` silent delivery (`crates/okur-macos/src/{reader_native.m, reader_native.rs, session.rs}`)**:
   - *Symptom*: In `macos-lab --app-read --speak`, `speech_started: 0, speech_finished: 0` and Alexey heard no speech on TextEdit EN/HE/RU.
   - *Root cause*: In CLI binaries without `NSApplicationMain`, `AVSpeechSynthesizerDelegate` callbacks require pumping `NSRunLoop.currentRunLoop`, and `synth.isSpeaking` remains `false` briefly after `speakUtterance:` before audio onset, causing `evaluate_app_once` to exit and call `shutdown()` immediately.
   - *Fix*: Added `aa_macos_pump_runloop_ms(uint32_t ms)`, `NativeSpeechDriver::has_pending_or_active()`, and per-step runloop pumping in `evaluate_app_once` and `run_session`. Added regression test `runloop_pump_returns_boundedly_for_cli_speech_delivery`.
2. **macOS `CGEventTap` live focus authority and process incarnation stability (`crates/okur-macos/src/reader_native.m`)**:
   - *Symptom*: On Stage 3A first run, `AllAloudValidation.app` exited early with `exit_reason: "target-exited"` despite remaining alive, and `interactive_commands` was `0` when sending chords.
   - *Root cause*: (a) `aa_macos_app_launch_epoch_ms` mixed `NSRunningApplication.launchDate` with `sysctl`; (b) `aa_macos_frontmost_pid` and `aa_macos_live_focus_identity` queried `NSWorkspace.sharedWorkspace.frontmostApplication`, which is AppKit-main-runloop cached and stale on the tap worker thread; (c) `CGEventTapCreate` used `kCGHIDEventTap` instead of `kCGSessionEventTap`.
   - *Fix*: Standardized `aa_macos_app_launch_epoch_ms` on kernel `sysctl(KERN_PROC_PID)` `p_starttime`, switched `aa_macos_frontmost_pid` to live `AXUIElementCreateSystemWide()` `kAXFocusedApplicationAttribute`, and switched tap location to `kCGSessionEventTap`. Added regression test `process_incarnation_is_canonical_and_stable_across_polls`.

## Scenario Matrix (Machine Checks vs. First-Person Listening)

| Stage / Scenario | Platform | Machine Result | First-Person Listening / Owner Observation | Disposition |
|---|---|---|---|---|
| 1. Preflight & harmless surrogate recovery (fresh 32-hex lease, closed-pipe handshake, targeted child stop) | macOS arm64 | `accessibility=true`, `input_monitoring=true`, `secure_input=false`, surrogate child cleanly terminated | Owner present; VoiceOver preserved | **PASS** |
| 1. Benign 6-case preflight (`verify-supervised-preview` via PS 5.1) | Win11 ARM64 VM | Framing rejection, duplicate ownership, wrong lease, targeted stop, deadline, `SPI_GETSCREENREADER=False` unchanged | Owner present; incumbent reader preserved | **PASS** |
| 2A. `--speech-smoke` (long utterance interruption + recovery) | macOS arm64 | `observations=31`, `first_onset_ms=43`, `recovery_onset_ms=0`, `rc=0` | Alexey confirmed hearing `"AllAloud speech recovery."` | **PASS** |
| 2A. Invalid voice refusal (`com.allaloud.invalid.voice.9999`) | macOS arm64 | `status="InvalidVoice"`, `rc=1` | Silent (no fallback voice spoken) | **PASS** |
| 2A. TextEdit EN (Samantha), HE (Carmit), RU (Milena) speech-only | macOS arm64 | Each `logical_utterances=5`, `speech_started=5`, `speech_finished=5`, `speech_idle=true`, `onset_p50_ms=1`, `ax_p50_ms=113–128ms`, `rc=0` | Alexey confirmed hearing English, then Hebrew, then Russian | **PASS** |
| 2B. Invalid voice refusal (`NonExistentVoice9999`) | Win11 ARM64 VM | `status="refused"`, `reason="speech-startup"`, `rc=1` | Silent (no fallback voice spoken) | **PASS** |
| 2B. Notepad Zira (interrupted via `stop-preview`) + David (completed) | Win11 ARM64 VM | Zira: `reason="stop-request"`, `speech_spoken=5`, `speech_idle=true`, `submit_p50_ms=17ms`; David: `reason="hold-deadline"`, `speech_spoken=5`, `speech_idle=true`, `submit_p50_ms=17ms`; `SPI_GETSCREENREADER=False` unchanged | Alexey confirmed hearing `"Alpha beta"` twice in two different English voices | **PASS** |
| 2B. Windows Hebrew / Russian local TTS voices | Win11 ARM64 VM | Not installed in Windows 11 ARM64 VM (only `en-US` SAPI/OneCore voices present) | Not run | **NOT RUN** (missing OS voice packs) |
| 3A. Synthetic fixture (`AllAloudValidation.app`) 15s `--allow-tap --speak` + password fail-open + fresh reopen | macOS arm64 | `interactive_commands=4`, `logical_utterances=4`, `protected_refusals=2`, `stale_speech_ignored=3`, `ax_p50_ms=1ms`, `onset_p50_ms=0ms`, `speech_idle=true`, `exit_reason="stop-file"`, `rc=0`; fresh reopen `protected_refusals=2`, `logical_utterances=0`, `rc=0` | Alexey confirmed title spoken and password field NOT announced or read | **PASS** |
| 3A. Real TextEdit 15s `--allow-tap --speak` (ordinary typing `z` + chords + stop) | macOS arm64 | `textedit_received_z=True`, `interactive_commands=3`, `logical_utterances=4`, `stale_speech_ignored=3`, `ax_p50_ms=5ms`, `onset_p50_ms=0ms`, `speech_idle=true`, `rc=0` | Alexey confirmed title spoken on Mac | **PASS** |
| 3B. Synthetic WinForms fixture 15s `--allow-hook --speak` + `ES_PASSWORD` fail-open + fresh reopen | Win11 ARM64 VM | `FIXTURE_ORDINARY_RECEIVED_Z=True`, `interactive_commands=4`, `logical_utterances=3`, `speech_spoken=3`, `protected_refusals=34`, `read_p50_ms=0ms`, `submit_p50_ms=30ms`, `hook_retired=true`, `speech_idle=true`, `rc=0`; reopen `protected_refusals=19`, `speech_spoken=0`, `rc=0` | Alexey confirmed hearing `"AllAloud title is Z AlphaBeta"` and no password spoken | **PASS** |
| 3B. Real Notepad 15s `--allow-hook --speak` (ordinary typing `z` + chords + stop) | Win11 ARM64 VM | `interactive_commands=4`, `logical_utterances=5`, `speech_spoken=5`, `read_p50_ms=0ms`, `read_p95_ms=1ms`, `submit_p50_ms=22ms`, `hook_retired=true`, `speech_idle=true`, `SPI_GETSCREENREADER=False`, `rc=0` | Confirmed with Stage 3B session | **PASS** |
| 4. Native Settings Preview packaging & disposable profile persistence/recovery | macOS arm64 / portable | `AllAloud Settings Preview.app` built, signed, zipped (`SHA-256 4224834516bc042819e40e53f4dc2a4bf9933646c21f36701f9ffaa16347bfbc`); `tests/packaging/test_qualification.py` 5/5 OK; `okur-macos-ui` + `okur-runtime` settings persistence/corrupt-file tests 14/14 PASS | Manual VoiceOver/keyboard walkthrough of Settings Preview UI window not yet executed by owner | **PARTIAL** (machine/packaging PASS; owner UI walkthrough NOT RUN) |
| 5. Finder + Safari (synthetic HTML) scoped AX probes | macOS arm64 | Finder `rc=0` (`ax_reads=1`, `ax_p50_ms=237ms`, `logical_utterances=2`); Safari `rc=0` (`ax_reads=1`, `ax_p50_ms=94ms`, `logical_utterances=5`) | Machine read-only probe only (no live web virtual-buffer navigation) | **PARTIAL** (scoped AX read PASS; full web browse mode NOT RUN) |
| 5. File Explorer + Microsoft Edge (synthetic HTML) scoped probes | Win11 ARM64 VM | Explorer `rc=0` (`reads=28`, `logical_utterances=2`, `read_p50_ms=0ms`); Edge `rc=0` (`reads=31`, `logical_utterances=2`, `read_p50_ms=0ms`) | Machine read-only probe only (no UIA web virtual-buffer navigation yet) | **PARTIAL** (scoped HWND focus/title PASS; full UIA web browse mode NOT RUN) |

## Remaining Limitations

- **Physical Windows x64**: Not tested on physical x64 hardware (hosted CI x64 compilation/tests/packaging only).
- **Windows Hebrew/Russian TTS**: Only English SAPI/OneCore voices are installed in the Parallels Windows 11 ARM64 VM; Hebrew/Russian Windows voice packs were not tested.
- **Automatic multilingual voice switching**: Preserved in `research/portable-multilingual` (13 unit tests passing); not yet wired into the single native speech owner.
- **Full browser virtual-buffer / Finder / Explorer rich navigation**: Scoped focus/title/edit probes pass on Safari/Finder and Edge/Explorer, but full UIA/AX web virtual-buffer heading/link/form browse mode is not yet implemented in the scoped supervised host.
- **Owner manual VoiceOver/keyboard walkthrough of `AllAloud Settings Preview.app` and Windows Settings Center**: Automated persistence/corrupt-file recovery and packaging tests pass; interactive owner UI walkthrough remains to be run.

## Honest Platform Dispositions

- **macOS Apple Silicon**: **READY FOR OWNER-SUPERVISED CLOSED-BETA SESSIONS** (controlled TextEdit & synthetic fixture reading/typing/interruption/protected-field isolation verified with first-person audible confirmation; not yet general daily-use or public beta).
- **Windows 11 ARM64 (Parallels VM)**: **READY FOR OWNER-SUPERVISED CLOSED-BETA SESSIONS** (controlled Notepad & synthetic WinForms fixture reading/typing/interruption/protected-field isolation verified with first-person audible confirmation; English voices only; not yet general daily-use or public beta).
- **Windows x64**: **HOLD** (hosted CI build/test/packaging green, but zero physical x64 native verification).
