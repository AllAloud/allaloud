# Native integration and real-app qualification checkpoint — 2026-12-28

Base commit: `1ce774511caffa99ffb591434daa3e7c5f118297` on `integration/xa11y-upstream`.
`Cargo.lock` SHA-256: `f35c9af5560c5bd07c12e93c00d1902c95b6e7b3d49a5a9ff113fff8924620c5` (all five `xa11y*` crates pinned to registry `=0.17.1`, single source identity verified across all 12 target/feature graphs).

## Dispositions (honest, per platform)

| Target | Disposition | Rationale |
|---|---|---|
| **macOS Apple Silicon** (`aarch64-apple-darwin`) | **Engineering checkpoint — ready for owner-authorized audible/tap session** | Native `okur-macos` reader seam implemented (scoped AX, `AXObserver`, persistent generation-fenced `AVSpeechSynthesizer` queue, opt-in fail-open `CGEventTap`). Non-speech real-app reads and stop-file retirement passed on `AllAloudValidation.app`, real **TextEdit** (multilingual EN/HE/RU + emoji + combining mark), and **Finder**. Owner-heard audible speech (`--speech-smoke`, `--fixture-speak`, `--speak`) and interactive `--allow-tap` require explicit owner authorization. |
| **Windows 11 ARM64** (`aarch64-pc-windows-msvc`, Parallels) | **Engineering checkpoint — ready for owner-authorized audible/hook session** | Native `0xAA64` binary built and verified. All 6 benign `supervised-preview-check` cases passed with `SPI_GETSCREENREADER` unchanged. Shared bounded `SessionGate` / `BoundedEventIngress`, lock-free `TargetInputGate`, `VerifiedSapi5`, `ScopedSessionHarness`, and `okur.exe supervised-session` implemented and verified on synthetic WinForms ordinary + `ES_PASSWORD` protected fields and real **Windows 11 Notepad** (multilingual EN/HE/RU + Unicode) with independent `stop-preview --lease-id` retirement. Owner-heard SAPI 5 speech (`--speak`), live hook (`--allow-hook`), Explorer/Edge interactive workflows, and Settings Center remain open. |
| **Windows x64** (`x86_64-pc-windows-msvc`) | **HOLD (hosted CI only)** | No physical x64 hardware available locally; verified via hosted `xa11y-foundation.yml` Windows x64 compile/clippy/test matrix only. |

## Environment and build receipts

- **macOS host**: macOS 27.2.1 (Build `26B131`), `arm64`, Rust `1.99.0 (b940084d7 2026-09-28)`, OpenSpec `1.10.0`.
  - Baseline `target/debug/macos-lab` (`1ce77451`): `Mach-O 64-bit executable arm64`, SHA-256 `5b3f30c8e55f6c2f1d1c288bf36c3adedca31e93f3320a7cd70cd14ac4b2d5ad`.
  - Preflight: `{"event":"preflight","accessibility":true,"input_monitoring":true,"secure_input":false}` (exit 0).
  - Installed local `AVSpeechSynthesizer` voices: 180 total (41 English, 1 Hebrew, 1 Russian).
- **Windows 11 ARM64 guest (Parallels)**: Windows `10.0.26300.10251`, `ARM64`, Session 1 interactive Default desktop, Rust `1.99.0-aarch64-pc-windows-msvc`, MSVC `14.44.35207`, Windows SDK `10.0.26100.0`, Windows PowerShell `5.1.26100.10248` (`pwsh` 7 not installed in guest).
  - Baseline `okur.exe` (`1ce77451`): `PE_MACHINE=0xAA64`, SHA-256 `04ffc70981f8ed16c6716718e942aaa5de07d26cabbc48ea401bf4ceaf3dbf3b`.
  - Phase B `okur.exe`: `PE_MACHINE=0xAA64`, SHA-256 `d94c774f6b1f5d81e638f503a8a45eba52b4eb3c224cab185cdef6c08641cbd8`.
  - Installed local SAPI 5 voices: Microsoft David Desktop (en-US), Microsoft Zira Desktop (en-US), Microsoft Aria Natural (en-US), Microsoft Ava Natural HD (en-US).

## Implemented native architecture

1. **Shared neutral contracts (`crates/okur-runtime/src/session.rs`, `speech/mod.rs`)**:
   - `SessionGate`: typed session ID, generation/document/output epoch fencing, monotonic `causal_seq` for distinct equal-text notifications (#2), stale callback retirement, and permanent `retire()`.
   - `BoundedEventIngress` / `BoundedEventReceiver`: bounded channel (default 128), nonblocking overflow accounting, pre-admission stale-generation and protected-payload refusal.
   - `TtsManager::new_verified`: strict verified native startup refusing failed init or missing requested voice with no silent or cross-provider fallback.
2. **Windows native reader (`crates/okur-windows`, `crates/okur`)**:
   - `hook/target_gate.rs` + `hook/windows.rs`: lock-free `TargetAuthority` gate checked inside `WH_KEYBOARD_LL` before `typed_char()` and key consumption; protected/unknown or out-of-scope focus fails open with zero printable character translation.
   - `tts/verified.rs`: `VerifiedSapi5` with selected voice ID readback, bounded 32-item queue, output-epoch cancellation, onset latency ring, and bounded idle teardown.
   - `scoped_reader.rs`: process incarnation (`OpenProcess` + `GetProcessTimes`), foreground/focus HWND ownership, pre-acquisition `native_window_text_allowed` (`ES_PASSWORD` / edit class check), bounded text/caret read with UTF-16 to scalar conversion, and post-read revalidation. Zero new `IUIAutomation` lines (structural ratchets 249 / 24 preserved).
   - `okur.exe supervised-session`: reuses `PreviewLease` (`AllAloud-supervised-session-v1 <lease_id>\n`, medium-integrity Default desktop, desktop mutex without takeover, independent `stop-preview --lease-id`, no SPI flag read/write, no disk profile writes).
3. **macOS native reader (`crates/okur-macos`)**:
   - `reader_native.m` / `reader_native.rs`: generalized scoped AX reader for any targeted PID + incarnation (`launchDate` with `sysctl(KERN_PROC_PID)` `p_starttime` fallback for persistent system processes like Finder), pre-acquisition privacy gate (`AXIsProcessTrusted`, `!IsSecureEventInputEnabled`, `AXSecureTextField` and unknown editable subrole refusal), `AXObserver` on a dedicated `CFRunLoop` thread, persistent generation-fenced `AVSpeechSynthesizer` driver wired to `speech_queue::Queue`, voice enumeration, and opt-in fail-open `CGEventTap` wired to `tap_policy::TapPolicy`.
   - `session.rs` + `macos-lab`: `--list-voices`, `--app-read PID`, and `--session --pid PID` with bounded channels, independent `--stop-file` retirement, and content-free latency receipts.

## Native qualification results (non-speech, non-hook)

### Windows 11 ARM64
- **Benign preflight (`supervised-preview-check`)**: PASS (`wrong_frame: refused`, `duplicate: refused`, `wrong_lease: refused`, `targeted_stop: retired`, `deadline: retired`, `global_flag_equal_before_after: true`, `flag_before: false`, `reader_activated: false`).
- **Synthetic WinForms ordinary multiline edit (EN/HE/RU + emoji + combining)**: PASS (`reason: stop-request`, `reads: 22`, `commands: 4`, `logical_utterances: 5`, `protected_refusals: 0`, `read_p50_ms: 0`, `read_p95_ms: 0`, `read_p99_ms: 1`, `global_flag_touched: false`).
- **Synthetic WinForms `ES_PASSWORD` field**: PASS (`reason: stop-request`, `reads: 0`, `commands: 0`, `logical_utterances: 0`, `protected_refusals: 25`, `global_flag_touched: false`).
- **Real Windows 11 Notepad (EN/HE/RU + emoji + combining)**: PASS (`reason: stop-request`, `reads: 26`, `commands: 4`, `logical_utterances: 5`, `protected_refusals: 0`, `read_p50_ms: 0`, `read_p95_ms: 0`, `read_p99_ms: 1`, `global_flag_touched: false`).
- **SPI screen-reader flag**: unchanged (`False` before and after).

### macOS Apple Silicon
- **Synthetic fixture background rejection (`--fixture-background`)**: PASS (`WrongTarget`, exit 0).
- **Synthetic fixture scoped read (`--app-read`) & live observer session (`--session`)**: PASS (`ax_reads: 1`, `commands: 4`, `logical_utterances: 5`, `ax_p50_ms: 236`; session `observer: true`, `exit_reason: stop-file`, `ax_p50_ms: 139`).
- **Real TextEdit (EN/HE/RU + emoji + combining)**: PASS (`--app-read`: `ax_reads: 1`, `commands: 4`, `logical_utterances: 5`, `ax_p50_ms: 305`; `--session`: `observer: true`, `exit_reason: stop-file`, `ax_p50_ms: 194`).
- **Real Finder (`--app-read --allow-background`)**: PASS (`ax_reads: 1`, `commands: 1`, `logical_utterances: 2`, `ax_p50_ms: 94`) after fixing `launchDate == nil` via `sysctl(KERN_PROC_PID)` `p_starttime`.
- **Observed native quirk (`--fixture-text`)**: `aa_macos_fixture_read` queries `kAXFocusedApplicationAttribute` on `AXUIElementCreateSystemWide()`, which returned `AA_STALE` when `AllAloudValidation.app` was launched from a background shell without interactive Cmd+Tab/click foregrounding. Owner-interactive foregrounding is required for `--fixture-text` / `--fixture-speak`.

## Owner-authorized tests ready to run

Keep VoiceOver / incumbent Windows reader available. No global auto-start or persistent settings are modified.

- **macOS audible & interactive checks**:
  1. `target/debug/macos-lab --speech-smoke` (verify audible start, immediate interruption, recovery, and teardown).
  2. Launch `dist/AllAloudValidation.app`, switch to it interactively, then run:
     - `sleep 5; target/debug/macos-lab --fixture-text <PID> 6`
     - `sleep 5; target/debug/macos-lab --fixture-speak <PID>`
     - Focus the secure field, then `sleep 5; target/debug/macos-lab --fixture-protected <PID>`
  3. Real TextEdit audible + opt-in tap check:
     - `target/debug/macos-lab --app-read <TEXTEDIT_PID> --speak`
     - `target/debug/macos-lab --session --pid <TEXTEDIT_PID> --duration-ms 15000 --speak --allow-tap --stop-file /tmp/aa-stop` (test `Ctrl+Shift+Cmd+Tab/T/L/K/Space/Esc` and `touch /tmp/aa-stop`).
- **Windows 11 ARM64 audible & interactive checks**:
  1. Run `okur.exe supervised-session --await-supervisor --lease-id <32-hex> --target-pid <NOTEPAD_PID> --hold-ms 15000 --speak --voice "Microsoft Zira Desktop - English (United States)"` (with closed-pipe frame `AllAloud-supervised-session-v1 <lease_id>\n`) and verify audible speech, interruption, and `okur.exe stop-preview --lease-id <32-hex>` retirement.
  2. Repeat with `--allow-hook` to verify fail-open typing in Notepad and password fields.
