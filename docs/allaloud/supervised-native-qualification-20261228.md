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

## Increment 2 — Safety Hardening & Real Web/File Navigation Slice (2026-12-28)

### 1. Native Safety Boundary Hardening
- **macOS authority-bearing focus check (`crates/okur-macos/src/reader_native.m`)**: Removed the cached `NSWorkspace.sharedWorkspace.frontmostApplication` fallback from `aa_macos_frontmost_pid()` and introduced `aa_macos_is_pid_frontmost(pid)` using live system-wide `kAXFocusedApplicationAttribute` / per-app live `kAXFrontmostAttribute` (50 ms bounded AX timeout). Any timeout, permission denial, or AX failure revokes authority, suppresses stale speech, and lets ordinary keys pass through.
- **Explicit CLI speech qualification failure (`crates/okur-macos/src/session.rs`, `bin/macos-lab.rs`)**: Added `speech_delivery_qualified(...)` and `speech_step_timeouts` so `--app-read --speak` and `--web-read --speak` fail explicitly (`status="speech-delivery-failed"`, `rc=1`) on missing start callback, missing completion, timeout, speech error, or non-idle exit rather than treating post-cancel idle as success.
- **Adversarial regressions (`okur-macos` 38/38 pass)**: Added `cli_speech_qualification_fails_on_missing_start_completion_or_timeout` and `tap_authority_rejects_rapid_app_switch_pid_reincarnation_and_aba_focus_change` covering PID reincarnation, rapid app switching, A→B→A focus change between admission and execution, and permission/AX revocation.

### 2. Real Native Web & File Navigation Slices (Portable `okur-core` `VirtualBuffer`)
- **macOS Safari (`crates/okur-macos/src/web_tree.rs`, `reader_native.m`, `session.rs`, `macos-lab --web-read`)**:
  - Bounded, password-redacted `AXWebArea` tree walker (`aa_macos_scoped_web_tree`, max 512 nodes / depth 16 / 1.5 s deadline, pre/post-walk incarnation & live foreground revalidation, `doc_hash` invalidation witness) + scoped `aa_macos_scoped_press`.
  - Live Safari synthetic HTML fixture (`h1`, `h2`, `p`, `ul/li`, `a`, `input[type=text]`, `input[type=password]`, `button`, EN/HE/RU/emoji): `rc=0`, `web_nodes=23`, `protected_redacted=1`, `walk_ms=102`, `nav_steps=6` (`Down`, `H`, `U`, `F`, `Enter`, `Escape`), `entered_forms_mode=true`, `exited_forms_mode=true`, `logical_utterances=8`, `speech_idle=true`.
- **macOS Finder (`reader_native.m`)**: Enriched `aa_macos_scoped_read` for `AXOutline`/`AXList`/`AXTable`/`AXBrowser` to inspect owned, non-protected selected rows/children for filename and selection state (`rc=0`, `ax_p50_ms=136`).
- **Windows 11 ARM64 Microsoft Edge (`crates/okur-windows/src/scoped_reader.rs`, `crates/okur/src/preview.rs`, `okur.exe supervised-web`)**:
  - Added `observe_scoped_web_document` (using existing `uia_capture::capture_foreground_document_quick()` + `okur_windows_model::uia_snapshot::to_aom`, COM MTA init, recursive password redaction, pre/post-walk incarnation & foreground revalidation, zero growth in `uia_outside_xa11y = 249`).
  - Rebuilt native ARM64 `okur.exe` (`SHA-256 28e4af29ca591416ac66e3fc4e30cbe4b68a12c197dcd47e21c917e43b942c81`).
  - Live Edge synthetic HTML fixture: `EDGE_WEB_RC=0`, `web_nodes=25`, `protected_redacted=1`, `walk_ms=102`, `nav_steps=6` (`Down`, `H`, `U`, `F`, `Enter`, `Escape`), `entered_forms_mode=true`, `exited_forms_mode=true`, `logical_utterances=8`, `global_flag_touched=false`.
- **Windows 11 ARM64 File Explorer (`crates/okur-windows/src/scoped_reader.rs`)**:
  - Enriched non-edit scoped observations via `uia_capture::focus_chain` + `okur_windows_model::event_trace::focus_event_from_chain` (carrying item name, selection state, folder name, and password redaction).
  - Live foreground File Explorer (`FG_PID=6260`): `EXPLORER_FG_RC=0`, `reads=11`, `logical_utterances=4`, `read_p50_ms=24`, `read_p95_ms=95`, `protected_refusals=0`, `global_flag_touched=false`.

### 3. Native Settings Verification & Manual Walkthrough Steps
- Automated checks: `okur-macos-ui` 9/9 pass + strict Clippy clean; `okur-runtime` settings persistence & corrupt-file recovery 13/13 pass; `tests/packaging/test_qualification.py` 5/5 pass; `AllAloud Settings Preview.app` built/signed/zipped cleanly.
- Manual owner walkthrough command (isolated disposable profile, VoiceOver preserved):
  ```bash
  open "/private/tmp/allaloud-stage4-pkg/AllAloud Settings Preview.app"
  ```
  Verify: `Cmd-,` opens Settings, `Tab`/`Shift+Tab`/arrows announce all 9 registry-backed labels and values, `Apply` persists to the fresh isolated directory, `Cancel` discards unapplied edits, `Done` closes dialog, `Cmd-Q` exits cleanly.

## Increment 3 — Interactive Web Navigation, Native Activation & Multilingual Coordination (2026-12-28)

### 1. Interactive Web Navigation & Activation Integrated into Real Session Loops
- **macOS `run_session` (`crates/okur-macos/src/{commands.rs, tap_policy.rs, reader_native.m, reader_native.rs, session.rs, bin/macos-lab.rs}`)**:
  - Added `BrowseCommand` (`Down`, `Up`, `H`/`Shift+H`, `U`/`Shift+U`, `F`/`Shift+F`, `B`/`Shift+B`, `L`/`Shift+L`, `P`/`Shift+P`, `Return` activate, `Escape` exit forms mode) with strict key-down/key-up pairing (`TapPolicy::handle_browse`) and coherent `TapAuthority::set_web_mode(browse_mode, forms_mode)`. Native `Cmd`/`Ctrl`/`Opt` shortcuts and ordinary typing in `forms_mode` ALWAYS pass through untouched.
  - Integrated automatic `AXWebArea` virtual-buffer loading, `doc_hash` invalidation on navigation/reload/tab-switch/app-switch, bounded periodic refresh (250 ms), live `doc_hash` revalidation before `scoped_press` (`AXPress`) activation (never activating stale or password nodes), and full buffer clearing on `revoke_session_state`.
  - Enriched Finder tracking: added optional `kAXSelectedRowsChangedNotification` / `kAXSelectedChildrenChangedNotification` subscriptions in `ScopedAxObserver` and included `name` + `selected` in `same_control` comparison so every Finder file/folder selection change triggers a fresh announcement.
  - Added regression test `browse_commands_preserve_shortcuts_and_ordinary_forms_typing` (`okur-macos` 39/39 pass, strict Clippy clean).
- **Windows `supervised-session` (`crates/okur-windows/src/{hook/target_gate.rs, scoped_reader.rs}`, `crates/okur/src/preview.rs`)**:
  - Added lock-free `BROWSE_MODE` / `FORMS_MODE` flags in `target_gate` (cleared automatically on `revoke` / `reset_unrestricted`) so the `WH_KEYBOARD_LL` hook admits browse-mode navigation keys without blocking and preserves 100% of ordinary typing in forms mode (`Escape` returns to browse mode).
  - Added `doc_hash` to `ScopedWebSnapshot` and `activate_scoped_web_node(incarnation, require_foreground, runtime_id)` (pre/post incarnation & foreground check, `text_acquisition_allowed` password guard, `uia_bridge::find_by_runtime_id` + `do_default_action`, zero growth in `uia_outside_xa11y = 249`).
  - Integrated automatic browser virtual-buffer refresh, `doc_hash` invalidation, stale buffer clearing on target/permission/protected loss, and live-verified UIA activation on `Enter` directly into `supervised-session`.
  - Verified on Windows 11 ARM64 (`okur.exe` SHA-256 `e13baebc3d7c209ced02705660b670adf8337e2276ef7a2a8a8b4e2031c110da`): `check-sources.ps1` + `check-structure.ps1` PASS, strict Clippy PASS, `okur` 26/26 PASS, `okur-windows` 82/82 PASS (2 pre-existing live ignored).

### 2. Multilingual Speech Coordination & Native Settings Verification
- **Multilingual coordination (`1572a246` preserved untouched)**: Reviewed `docs/allaloud/multilingual-workspace-admission-20261228.md` and ran `cargo test --locked -p okur-language` + `cargo test --locked -p okur-runtime --features multilingual-routing` (52/52 PASS, including `multilingual_voice_settings_survive_restart_and_explicit_off_override`), strict Clippy PASS, `openspec validate --all --strict` 21/21 PASS. No second speech scheduler created; native provider catalog readback (`tasks 2.1–2.4`) remains explicitly tracked under `admit-multilingual-speech-routing`.
- **Native Settings**: `okur-macos-ui` 9/9 PASS + strict Clippy clean; `tests/packaging` 5/5 PASS. **Owner manual VoiceOver/keyboard walkthrough PASS**: Alexey opened `AllAloud Settings Preview.app` on macOS, read all settings accurately with VoiceOver, and modified every setting cleanly.

### 3. Three-Outcome Qualification Status (Machine vs. Audible)
- **Outcome 1 (Native AX/UIA observation + virtual-buffer/activation wiring)**: **PASS** (macOS Apple Silicon & Windows 11 ARM64).
- **Outcome 2 (Synthesized utterance & speech lifecycle)**: **PASS** for TextEdit/Notepad/fixtures (Stages 2–3); ready to run for interactive Safari/Finder & Edge/Explorer.
- **Outcome 3 (Human-confirmed audible output & usability)**:
  - **PASS** for TextEdit/Notepad/fixtures + EN/HE/RU macOS speech + EN Windows Zira/David speech + protected-field isolation.
  - **PENDING OWNER AUTHORIZATION**: Interactive audible Safari/Finder (`macos-inc3-interactive.py`) and Edge/Explorer (`win-inc3-interactive.ps1`) walkthroughs + manual VoiceOver walkthrough of `AllAloud Settings Preview.app`.
  - **UNVERIFIED / HOLD**: Physical Windows x64 hardware; Windows Hebrew/Russian audible TTS (voice packs not installed in VM).

### 3. Owner-Authorized Interactive Audible Walkthroughs (2026-12-28)
- **macOS Safari (`--session --allow-tap --speak` Samantha, 15s bounded)**:
  - Fixed `aa_macos_scoped_web_tree` `doc_hash` to mix walked node count & element hashes so DOM load completion (1 → 23 nodes) always refreshes the virtual buffer, and announced the loaded page on fresh buffer load.
  - Machine receipt: `rc=0`, `web_refreshes=4`, `interactive_commands=6`, `logical_utterances=4`, `web_p50_ms=5ms`, `ax_p50_ms=2ms`, `onset_p50_ms=1ms`, `stale_signals_dropped=1`, `stale_speech_ignored=2`, `speech_idle=true`, `speech_errors=0`.
  - First-person listening (Alexey): confirmed hearing `"AllAloud Interactive Web Fixture"` 3 times in Safari.
- **macOS Finder (`--session --allow-tap --speak` Samantha, 12s bounded)**:
  - Machine receipt: `rc=0`, `ax_events=6`, `logical_utterances=2`, `ax_p50_ms=2ms`, `onset_p50_ms=0ms`, `speech_idle=true`, `speech_errors=0`.
  - First-person listening (Alexey): confirmed hearing `"AllAloud..."` start inside Finder before stopping cleanly on stop-file.
- **Windows 11 ARM64 Microsoft Edge (`--allow-hook --speak` Zira, 15s bounded, `okur.exe` SHA-256 `b62284aba18c36a56c877ceb898664790ae82c1e565fcb8c12744fa27eedf8d3`)**:
  - Fixed browser detection in `supervised-session` to check `window_class`, `top_window_class`, and `element_class` (`Chrome_*`, `MozillaWindowClass`, `RootWebArea`), and announced fresh web page load.
  - Machine receipt: `EDGE_INT_RC=0`, `reads=196`, `web_refreshes=2`, `native_activations=1`, `interactive_commands=7` (`H`, `U`, `F`, `Enter` forms mode, `z` typing pass-through, `Esc` browse mode, `B`, `Enter` live UIA activation), `logical_utterances=10`, `speech_spoken=10`, `read_p50_ms=14ms`, `web_p50_ms=28ms`, `submit_p50_ms=20ms`, `hook_retired=true`, `speech_idle=true`, `global_flag_touched=false`.
  - First-person listening (Alexey): confirmed hearing Zira (female voice) read multiple web elements in Edge (`"first woman that read many things"`), followed by David (male voice) reading `"allaloud alpha beta"` in File Explorer.
- **Windows 11 ARM64 File Explorer (`--allow-hook --speak` David, 12s bounded)**:
  - Machine receipt: `EXPLORER_INT_RC=0`, `reads=85`, `logical_utterances=4`, `speech_spoken=4`, `read_p50_ms=19ms`, `submit_p50_ms=48ms`, `hook_retired=true`, `speech_idle=true`, `global_flag_touched=false`.
  - First-person listening (Alexey): confirmed hearing Windows Explorer speak live (`"now it reads, I hear the sound"`).

- **Windows 11 ARM64 OneCore EN / HE / RU (`Microsoft Zira` `en-US`, `Microsoft Asaf` `he-IL`, `Microsoft Irina` `ru-RU`; `okur.exe` SHA-256 `ccbc122cfb781b07c9432a21c85975a01a490d2e26aa2917b4308c6adc89fa10`)**:
  - Wired `OneCoreEngine` alongside `Sapi5Engine` inside `VerifiedSapi5` (`crates/okur-windows/src/tts/verified.rs`) with strict exact ID/name matching, zero silent fallback, and generation-safe `switch_voice`. Added regression test `onecore_voice_selection_and_strict_switch_refuses_unknown` (3/3 `verified` tests PASS, ratchets + strict Clippy PASS).
  - Live Notepad EN/HE/RU receipts (`0` errors, `speech_idle=true`, `global_flag_touched=false`):
    - `INVALID_VOICE_RC=1` (`speech-startup`)
    - **EN (`Microsoft Zira`)**: `EN_RC=0`, `reads=325`, `logical_utterances=5`, `speech_spoken=5`, `read_p50_ms=0ms`, `submit_p50_ms=0ms`
    - **HE (`Microsoft Asaf`)**: `HE_RC=0`, `reads=336`, `logical_utterances=5`, `speech_spoken=5`, `read_p50_ms=0ms`, `submit_p50_ms=0ms`
    - **RU (`Microsoft Irina`)**: `RU_RC=0`, `reads=334`, `logical_utterances=5`, `speech_spoken=5`, `read_p50_ms=0ms`, `submit_p50_ms=0ms`
  - First-person listening (Alexey): confirmed hearing all three voices — English, Hebrew, and Russian — on Windows 11 ARM64 Notepad.
- **Windows 11 Notepad (`RichEditD2DPT`) `EM_GETSEL` CRLF caret-drift bug caught and fixed (`crates/okur-windows/src/scoped_reader.rs`, `okur.exe` SHA-256 `d54400bd5b9f0d741e80a33aa2f82357bd42333eb86db54a86cddad9e6b89db4`)**:
  - *Symptom*: Interactive 3-line navigation (`Insert+Up` → `Down` → `Insert+Up` → `Down` → `Insert+Up`) on Windows 11 Notepad spoke `"line 1, BLANK, line 2"` in EN/RU and repeated line 2 in HE.
  - *Root cause*: `RichEditD2DPT` returns `\r\n` (2 UTF-16 code units per line break) from `WM_GETTEXT` while `EM_GETSEL` counts line breaks as 1 code unit (`\r`).
  - *Fix*: Added `is_richedit_class` CRLF→LF normalization before mapping `EM_GETSEL` UTF-16 offsets to scalar indices, plus regression test `richedit_crlf_em_getsel_offsets_land_on_exact_lines_en_he_ru` (`scoped_reader` 5/5 PASS, strict Clippy PASS).
  - *Re-test receipts*: EN (`Microsoft Zira`), HE (`Microsoft Asaf`), RU (`Microsoft Irina`) each `rc=0`, `interactive_commands=3`, `logical_utterances=4`, `speech_spoken=4`, `speech_errors=0`, `read_p50_ms=0ms`, `submit_p50_ms=0ms`, `hook_retired=true`, `speech_idle=true`.
  - *First-person listening (Alexey)*: confirmed `"Wow, now it was perfect!"` — accurate Line 1 → Line 2 → Line 3 reading in English, Hebrew, and Russian.
- **macOS TextEdit 3-line EN / HE / RU interactive keyboard navigation & double-press spelling fix (`crates/okur-macos/src/session.rs`)**:
  - *Symptom*: First run spelled lines letter by letter in Hebrew/Russian and repeated the window title in English.
  - *Root causes*: (1) `run_session` used a synthetic `command_clock += 100` (< `DOUBLE_PRESS_MS = 350`), causing consecutive `Say Line` presses seconds apart to trigger double-press spelling; (2) transient `ReaderError::Stale` during caret movement wiped `last_snapshot = None`, triggering spurious title re-announcements.
  - *Fix*: Switched `key.time_ms` to real monotonic wall-clock `session_start.elapsed()`, kept full revocation on `WrongTarget`/`Protected`/`PermissionDenied` while dropping only transient same-foreground `Stale` snapshots, and added regression test `real_elapsed_timestamps_prevent_accidental_double_press_spelling` (`okur-macos` 40/40 PASS, strict Clippy PASS).
  - *Re-test receipts*: EN (Samantha), HE (Carmit), RU (Milena) each `rc=0`, `interactive_commands=3`, `ax_p50_ms=3ms`, `onset_p50_ms=0ms`, `speech_errors=0`, `speech_idle=true`.
  - *First-person listening (Alexey)*: confirmed much better across all three languages with all three lines pronounced accurately in English, Hebrew, and Russian (no accidental spelling; second line spoke on both `DownArrow` passive navigation and the explicit `Say Line` command as expected).
- **Opt-in automatic mixed-language EN ↔ HE ↔ RU voice switching in a single sentence (`crates/okur-macos/src/{reader_native.rs, session.rs, bin/macos-lab.rs}`, `crates/okur-windows/src/tts/verified.rs`, `crates/okur/src/{cli.rs, preview.rs}`)**:
  - Added opt-in `--voice-en`, `--voice-he`, `--voice-ru` strictly verified local voice routing (`split_script_runs` + single native speech owner; no second scheduler, no `Cargo.lock` change, strict refusal if any requested voice is unavailable).
  - **Windows 11 ARM64 OneCore (`Microsoft Zira` → `Microsoft Asaf` → `Microsoft Irina`, `okur.exe` SHA-256 `f931c241d4ec5c989d486a9f5118813844ef909da61e01c1dbd34d33bf522395`)**: `WIN_MIXED_RC=0`, `interactive_commands=1`, `logical_utterances=2`, `speech_spoken=4`, `speech_errors=0`, `speech_idle=true`, `submit_p50_ms=0ms`, `verified` unit tests 4/4 PASS. First-person listening (Alexey): confirmed `"Now it was correct"` on `"Hello world. שלום עולם. Привет мир!"`.
  - **macOS Apple Silicon AVSpeech (`Samantha` → `Carmit` → `Milena`)**: `MAC_MIXED_RC=0`, `interactive_commands=1`, `onset_p50_ms=0ms`, `speech_errors=0`, `speech_idle=true`, `okur-macos` 41/41 PASS. First-person listening (Alexey): confirmed first mixed-language run on macOS was `"perfect"`. Added single bounded 20 ms retry on transient same-target `ReaderError::Stale` in `crates/okur-macos/src/session.rs` (never retrying `Protected`/`PermissionDenied`/`WrongTarget`).
- **Windows SAPI 5 COM language & rate readback (`crates/okur-windows/src/tts/sapi5.rs`)**:
  - Implemented live COM `ISpVoice::GetRate(&mut rate)` readback and `Attributes\Language` hex LCID → BCP-47 mapping (`409` → `en-US`, `40D` → `he-IL`, `419` → `ru-RU`, etc.).
  - Verified on Windows 11 ARM64: `check-sources.ps1` + `check-structure.ps1` PASS, strict Clippy PASS, `sapi5` tests 2/2 PASS (`sapi5_lcid_attribute_maps_known_languages_and_rejects_unknown`, `sapi5_com_rate_readback_and_voice_languages_are_populated`), and `okur.exe voices --engine sapi5` now reports `Some("en-US")` for David/Zira/Aria/Ava and `Some("ru-RU")` for Irina Desktop.
- **Native local voice catalog metadata & corrupt-profile recovery hardening (`crates/okur-macos/src/{reader_native.m, reader_native.rs, bin/macos-lab.rs}`, `crates/okur-macos-ui/src/preview.rs`)**:
  - Enriched `aa_macos_list_voices` and `VoiceDescriptor` with `AVSpeechSynthesisVoice` quality (`default`/`enhanced`/`premium`), round-trip `voiceWithIdentifier:` local verification (`verified_local`), and macOS 14+ `voiceTraits` (`is_novelty`, `is_personal`), plus `macos-lab --list-voices --catalog-json` for sanitized local EN/HE/RU catalog evidence (`total=180`, `verified_local=180`, `en=41`, `he=1`, `ru=1`, confirming `com.apple.voice.compact.en-US.Samantha`, `com.apple.voice.compact.he-IL.Carmit`, `com.apple.voice.compact.ru-RU.Milena`).
  - Added regression test `voice_quality_mapping_and_catalog_metadata` (`okur-macos` 42/42 PASS) and `corrupt_settings_file_loads_defaults_and_save_refuses_to_clobber` (`okur-macos-ui` 10/10 PASS on macOS Apple Silicon, 9/9 PASS on Windows 11 ARM64; `okur-windows --lib` 87/87 PASS, 2 live ignored; `check-sources.ps1` + `check-structure.ps1` PASS; `check-xa11y-registry.py` PASS; `openspec validate --all --strict` 21/21 PASS). Hosted CI run [52403461092](https://github.com/AllAloud/allaloud/actions/runs/52403461092) passed **5/5 green** on `f3406f38c912774103b38d546c2fdb98b73ba8e3`.
- **Closed-beta readiness increment (2026-12-29): verified synthesizer rate/volume readback, Windows passive edit navigation, isolated profile relaunch persistence, and dual-platform run sheet**:
  - **macOS (`crates/okur-macos`)**: Added `SpeechTuning` (`--rate -10..=10`, `--volume 0..=100`) mapped to `AVSpeechUtterance` (`0.25..=0.75`, `0.0..=1.0`) with actual `AVSpeechUtterance.rate` / `volume` readback (`applied_rate_milli`, `applied_volume_milli`) returned from Objective-C into `SpeechMetrics` and `SessionReceipt`, plus regression test `speech_tuning_maps_logical_rate_and_volume_monotonically` (`okur-macos` **43/43 PASS**).
  - **Windows ARM64 (`crates/okur-windows`, `crates/okur`)**: Implemented live COM `ISpVoice::GetVolume` readback in `Sapi5Engine`, live WinRT `SpeechSynthesizerOptions::{SpeakingRate, AudioVolume}` synchronous readback in `OneCoreEngine`, strict range rejection and verified readback in `VerifiedSapi5::{set_rate, set_volume}` wired to `okur.exe supervised-session` / `supervised-web` (`--rate`, `--volume`), plus non-consuming (`PassThrough`) passive edit navigation keys (`Left`/`Right`/`Up`/`Down`/`Home`/`End`/`Backspace`/`Delete`) in `supervised-session`. Verified on Windows 11 ARM64 (`okur.exe` SHA-256 `d9a2d09fb2a583e5e4db4e9a9d2c524d051a741ef0e2536547621b7c6562e367`, `okur-windows --lib` **87/87 PASS**, `okur --lib` **26/26 PASS**, `okur-macos-ui` **10/10 PASS**, strict workspace Clippy 0 warnings, `check-sources.ps1` + `check-structure.ps1` PASS). Interactive-desktop benign preflight (`ALEXEYSTREL6E17\ais`, Session 1, Medium integrity, `WinSta0\Default`, `uiAccess=false`) passed all checks: wrong-frame refusal, hold-deadline retirement, duplicate-owner refusal, wrong-lease stop refusal, targeted stop retirement, out-of-range `--rate 15` refusal (`speech-tuning`), and `SPI_GETSCREENREADER` unchanged (`before=1, after=1`). Also documented live Windows SAPI 5 catalog finding: local offline `TTS_MS_*` Desktop voices coexist with `NaturalVoiceEnumerator\Edge-* Online (Natural)` network voices; offline qualification strictly uses local OneCore (`Microsoft Zira`, `Microsoft David`, `Microsoft Asaf`, `Microsoft Irina`, `Microsoft Pavel`).
  - **macOS Settings UI (`crates/okur-macos-ui`)**: Added `.allaloud-isolated-preview` marker-guarded `IsolatedProfile::reopen` (`--isolated-profile-reopen`) loading persisted `settings.toml` into `Preview` while strictly refusing unmarked directories (live profiles), plus regression test `isolated_profile_reopen_restores_persisted_settings_and_refuses_unmarked_dirs` (`okur-macos-ui` **11/11 PASS** on macOS, **10/10 PASS** on Windows ARM64).
  - **Repeatable Owner-Supervised Run Sheet**: Published [supervised-closed-beta-runsheet-20261229.md](supervised-closed-beta-runsheet-20261229.md) covering pre-session safety, keyboard-only Settings UI save/quit/relaunch, EN/HE/RU voice + rate/volume audible check, mixed-language switching, editing/selection/Say All/interruption, Safari/Edge web navigation, and Finder/Explorer navigation.
  - **Remaining items before daily-use beta / public distribution**:
    - Owner-supervised audible verification of the new `--rate` / `--volume` controls, Say All + mid-utterance interruption, Windows passive arrow/selection navigation, and macOS `--isolated-profile-reopen` manual relaunch walkthrough (NOT RUN yet — awaits owner presence).
    - Full wiring of `admit-multilingual-speech-routing` (`okur-language` planner + persisted per-language profiles) into the native single speech owner and native Settings UI voice picker.
    - Multi-app daily-use session orchestration (seamless continuous app-to-app tracking without per-PID scoping), signed/notarized installers, and **physical Windows x64 hardware qualification**.

## Honest Platform Dispositions

- **macOS Apple Silicon**: **READY FOR OWNER-SUPERVISED CLOSED-BETA SESSIONS** (controlled TextEdit, Safari, Finder, Settings Preview, and synthetic fixture reading/typing/interruption/EN+HE+RU speech/protected-field isolation verified with first-person audible confirmation; rate/volume audible check and relaunch manual check staged; not yet general daily-use or public beta).
- **Windows 11 ARM64 (Parallels VM)**: **READY FOR OWNER-SUPERVISED CLOSED-BETA SESSIONS** (controlled Notepad, Microsoft Edge, File Explorer, and synthetic WinForms fixture reading/typing/interruption/EN+HE+RU OneCore speech/protected-field isolation verified with first-person audible confirmation; rate/volume and passive-edit audible check staged; not yet general daily-use or public beta).
- **Windows x64**: **HOLD** (hosted CI build/test/packaging green, but zero physical x64 native verification).
