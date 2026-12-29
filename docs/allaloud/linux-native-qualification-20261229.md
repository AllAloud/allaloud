# AllAloud Linux Native Foundation & Xvfb Private-Beta Qualification Ledger (2026-12-29)

- **Repository / Branch**: `AllAloud/allaloud`, sole active line `integration/xa11y-upstream`
- **Verified Implementation Commit**: `a9f84981c0b492c82d30387d2914b0f4caf9d7a1`
- **Hosted Cross-Platform CI Receipt**: GitHub Actions run [52630050652](https://github.com/AllAloud/allaloud/actions/runs/52630050652) (**7/7 jobs green**: `ubuntu-24.04` x64 Linux native, `ubuntu-24.04-arm` ARM64 Linux native, `windows-2025` x64, `windows-11-arm` ARM64, `macos-15` ARM64, `ubuntu-24.04` portable replay, and OpenSpec/dependency/reference integrity)
- **Toolchain**: Rust `1.99.0` (`b940084d7`), Ubuntu 24.04 LTS (`x86_64` & `aarch64`), GTK 4 (`gtk4 0.10`), AT-SPI2 (`at-spi2-core`), Speech Dispatcher `0.12.0-rc2` + eSpeak NG, PulseAudio isolated null sinks, Xvfb + keyless Fluxbox
- **Upstream Accessibility Dependency**: Unmodified published crates.io `xa11y`, `xa11y-core`, `xa11y-linux`, `xa11y-macos`, `xa11y-windows` **0.17.2** (verified across all 4 target architectures × 3 feature modes by `.agents/scripts/check-xa11y-registry.py`; no fork, no unapproved upstream PR)
- **Capability & Privacy Audit**: [linux-xa11y-capability-map-20261229.md](linux-xa11y-capability-map-20261229.md)
- **OpenSpec Change**: [qualify-linux-native-foundation](../../openspec/changes/qualify-linux-native-foundation/proposal.md) (`openspec validate --all --strict`: 22/22 passed)

> **Environment & Evidence Boundary**: All Linux native qualification runs below executed inside **isolated GitHub Actions Linux VMs (`ubuntu-24.04` x64 and `ubuntu-24.04-arm` ARM64)** under a private `Xvfb` display, private `dbus-run-session` + AT-SPI2 bus, and isolated PulseAudio null sinks (zero speaker output, zero physical desktop interaction, zero root/`/dev/uinput`). Xvfb/VM measurements are explicitly separated from physical Linux desktop behavior and human-audible acoustics (`human_audible_verified=false`).

## 1. Evidence Tier Classification

1. **Isolated Linux Xvfb Native Test (`XVFB-OS PASS`)**: Executed against real Ubuntu 24.04 OS interfaces (AT-SPI2 D-Bus, published `xa11y-linux 0.17.2`, GTK 4 fixtures + live GTK 4 `okur-ui` Control Center, Google Chrome on `web-beta-fixture.html` on x64, EWMH + `/proc/<pid>/stat` incarnation, real XInput2 passive grabs + XTEST synthetic keystrokes + 200 ms watchdog + `SIGKILL` grab cleanup, real Speech Dispatcher `0.12.0-rc2` + eSpeak NG + isolated PulseAudio dual null-sink PCM monitor capture + sink-switch & daemon restart recovery, 5-second ordinary sessions, `SIGKILL` rollback, and portable `.tar.gz` extraction/tamper-refusal/rollback).
2. **Deterministic Model & Stress Fixture (`FIXTURE PASS`)**: Unit tests across `okur-linux-model` (97 tests), `okur-linux` (12 tests including Unix socketpair malformed-reply and 2 s bounded handshake timeout), `okur` (13 tests), `okur-runtime --features multilingual-routing`, `tests/packaging` (9 tests), `native_qualification_lab` (9/9), `perf_qualification`, and `--release` `sustained_stress_25k`.
3. **Physical Linux Desktop / Human Acoustic / Wayland Gate (`PHYSICAL/HUMAN HOLD`)**: Physical Linux X11 desktop session, human-audible EN/HE/RU listening through real speakers/headphones, physical IME composition, Orca coexistence/handover, and physical Wayland compositor consent testing (GNOME Mutter / KDE KWin).

## 2. Feature-by-Feature Linux Qualification Disposition

| Feature Area | Implementation & Production Entry Points | Verified Evidence (Run `52630050652`) | Disposition |
| --- | --- | --- | --- |
| **Single Runtime & Pre-Read AT-SPI2 Privacy** | Shared `NativeReaderRuntime` wired to `LinuxForegroundDiscovery` (EWMH + `/proc/<pid>/stat`), `LinuxPerAppSubscriptions` (zero-value metadata-only `zbus 5` signals), `AtspiBusClient` (two-phase `GetRole`+`GetState`+non-value `GetAttributes` gate before any `Name`/`Description`/`Text`/`Value` read), and `verify_published_xa11y_linux` (`0.17.2`) | **`XVFB-OS PASS` (x64 & ARM64)**: Owned GTK 4 fixtures A & B (`166` nodes, `protected_nodes_withheld=1`, `password_node_pre_read_ok=true`, zero canary bytes in AOM/speech/logs, `dbus_reconnect_ok=true`, `xa11y_0172_probe` PASS, `focus_handled_ok=true`, `caret_action_ok=true`, `button_action_ok=true`, `semantic_action_ok=true`, `switch_ok=true`, `stale_rejected_ok=true`, `clean_teardown=true`). **Real Google Chrome (x64)** on `web-beta-fixture.html`: `289` live AT-SPI2 nodes, `protected_nodes_withheld=1`, `secret_canary_leaked=false`, `xa11y_0172_probe` PASS. | **Qualified for supervised X11 vertical slice** |
| **Safe Focus-Bound X11 Keyboard & Emergency Stop** | `X11InputAuthority` (lock-free `SeqCst` atomics, starts fail-open), `find_window_xid_for_pid` (`_NET_CLIENT_LIST` + `MapState::VIEWABLE`), `X11ScopedKeyHook` (strictly window-scoped XI2 passive grabs, 200 ms independent replay watchdog, lock-free `emergency_stop_lock_free()`) | **`XVFB-OS PASS` (x64 & ARM64)**: Real XTEST synthetic keys on Fixture A: `fail_open_replays=1` (0 consumed while fail-open), `keys_consumed=1` (`h`), `keys_passed_through=1` (`b`), `watchdog_replays=1` (`w` stalled 320 ms > 200 ms timeout), `emergency_stop_us=211 µs` (x64) / `165 µs` (ARM64); protected focus immediately revoked fail-open; forced `SIGKILL` of active hook holder released X11 grabs cleanly (`x11-sigkill-recovery.json`: `passed=true`). | **Qualified in isolated Xvfb**; physical desktop/IME/Orca **`PHYSICAL/HUMAN HOLD`** |
| **Wayland Capability & Compatibility Assessment** | `okur-linux-model/src/session.rs` (`classify_linux_session`, `COMPOSITOR_COMPATIBILITY_MATRIX`), `okur-linux/src/wayland_probe.rs` (read-only D-Bus probe of `org.a11y.Bus`, `org.freedesktop.a11y.Manager`, `org.freedesktop.portal.Desktop` — zero `/dev/uinput` or root bypass) | **`XVFB-OS PASS` (x64 & ARM64)**: Pure X11 classified `x11_vertical_slice_ready=true, wayland_beta_ready=false`; simulated `WAYLAND_DISPLAY=wayland-0 XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=ubuntu:GNOME` classified `GnomeMutter`, `keyboard_mode=fail_closed_ordinary_input_fail_open`, `x11_vertical_slice_ready=false`, `wayland_beta_ready=false`, `ordinary_input_fail_open=true`. | **Wayland Beta: HONEST HOLD** (see Section 5 matrix) |
| **Speech Dispatcher / SSIP Single Speech Owner** | `Provider::LinuxSpeechDispatcher`, `classify_linux_ssip_availability` (offline modules admitted; remote/cloud & `dummy` refused), `LinuxSpeechDispatcherSink` (`NativeSpeechSink` with 32,768-line bounded reader, eSpeak NG base-voice filter, 2 s bounded handshake/reply timeout, EN/HE/RU & mixed routing, rate/volume, interruption, reconnect, PulseAudio null-sink monitor PCM capture) | **`XVFB-OS PASS` (x64 & ARM64)**: `131` verified offline local eSpeak NG base voices (`8` EN, `1` HE, `2` RU), `missing_voice_safe_fallback=true`, `protected_refused=true`, `bad_voice_refused=true`, `secret_canary_leaked=false`, `7` EN/HE/RU/mixed utterances (`6` switches), isolated monitor PCM verified (`~350.7 KB`, `~121.6k` non-silent frames, `216‰` max RMS), sink-switch (`null` -> `null_b`) + `pkill speech-dispatcher` restart recovery PASS on both arches. **`FIXTURE PASS`**: malformed reply & 2 s unresponsive socketpair timeout tests PASS. | **Verified via isolated null-sink PCM**; human audible speakers **`PHYSICAL/HUMAN HOLD`** |
| **Native GTK 4 AllAloud Control Center** | `crates/okur/src/linux_control.rs` (`LinuxLiveRuntimeControl`, `okur control-center`, `okur settings-preview`, `okur doctor`, `okur qualify-multilingual-catalog`) + `crates/okur-ui/src/gtk.rs` (`ScrolledWindow`, `AccessibleProperty::Label` & `LabelledBy`, high-contrast/large-text respect) + cross-platform explicit `"cancel"` button fix in `CanonicalSettingsController` | **`XVFB-OS PASS` (x64 & ARM64)**: `okur control-center --headless-check` PASS (`131` local voices, `28` controls, `0` unlabeled, starts Off, Re-check stays Off, live Apply reload, 600 ms wedged-worker emergency stop `<300 ms`, persist/cancel/reset/simultaneous/unmarked/corrupt all PASS). **Live GTK 4 AT-SPI2 audit** (`gtk-control-center-a11y.json`): `199` AT-SPI2 nodes, `25` focusable interactive controls, **`0` unlabeled** on both x64 & ARM64. | **Complete & Automated-Verified**; physical Orca/high-contrast walkthrough **`PHYSICAL/HUMAN HOLD`** |
| **Portable Linux Private-Beta Archives (x64 & ARM64)** | `tests/packaging/qualification.py linux-beta` (ELF64 `e_machine` check, `SHA256SUMS`, `Launch-AllAloud-Linux-Private-Beta.sh`, `LINUX-BETA-READ-ME-FIRST.txt`, no system install, no autostart service) | **`XVFB-OS PASS` (x64 & ARM64)**: Both `AllAloud-linux-private-beta-x64.tar.gz` and `AllAloud-linux-private-beta-arm64.tar.gz` staged, extracted, `sha256sum -c SHA256SUMS` 13/13 OK, `./okur doctor` OK, tamper refusal PASS, clean `rm -rf` rollback PASS; `tests/packaging` 9/9 PASS. | **Qualified Candidate Archives Ready** (not a public release) |

## 3. Separated Speech Delivery & Isolated Monitor PCM Telemetry (`XVFB-OS PASS`, `human_audible_verified=false`)

> **Mandatory measurement separation**: SSIP command submission (`submit`), Speech Dispatcher protocol start notification (`ssip_begin`), isolated PulseAudio null-sink PCM waveform arrival (`first_pcm`), and SSIP cancellation acknowledgement (`cancel_ack`) are reported in distinct columns. SSIP notifications are **never** labeled as measured speaker audio; `human_audible_verified` is strictly `false`.

| Runner / Phase | Utterances / Switches | PCM Bytes / Non-Silent Frames / Max RMS | SSIP Submit (`p50`/`p95`) | SSIP `BEGIN` (`p50`/`p95`) | Isolated Monitor First PCM (`p50`/`p95`) | Cancel Ack (`max`) | Human Audible |
| --- | --- | --- | --- | --- | --- | --- | --- |
| **Linux x64** (`ubuntu-24.04`) — Null Sink A | `7` / `6` | `350,756` B / `121,583` frames / `216`‰ | `248 µs` / `278 µs` | `2.34 ms` / `4.89 ms` | `15.13 ms` / `58.19 ms` | `118 µs` | **No** (`false`) |
| **Linux x64** (`ubuntu-24.04`) — Post Sink-Switch B & `speech-dispatcher` Restart | `7` / `6` | `350,472` B / `121,736` frames / `216`‰ | `249 µs` / `261 µs` | `2.75 ms` / `6.20 ms` | `14.06 ms` / `57.94 ms` | `121 µs` | **No** (`false`) |
| **Linux ARM64** (`ubuntu-24.04-arm`) — Null Sink A | `7` / `6` | `350,636` B / `121,626` frames / `216`‰ | `206 µs` / `256 µs` | `1.85 ms` / `4.68 ms` | `13.81 ms` / `56.94 ms` | `113 µs` | **No** (`false`) |
| **Linux ARM64** (`ubuntu-24.04-arm`) — Post Sink-Switch B & `speech-dispatcher` Restart | `7` / `6` | `351,188` B / `121,639` frames / `216`‰ | `211 µs` / `277 µs` | `2.23 ms` / `4.73 ms` | `14.00 ms` / `56.75 ms` | `121 µs` | **No** (`false`) |

## 4. Runtime Resource Bounds & Cross-Platform `--release` 25K Sustained Stress Comparison

### 4A. Controlled 5-Second Ordinary Linux Runtime Session & `SIGKILL` Rollback (`XVFB-OS PASS`, Debug Build)

| Linux Runner | Wall Time / Polls | User + Sys CPU | Peak MaxRSS | Normal Stop Latency | `SIGKILL` Forced-Kill Relaunch |
| --- | --- | --- | --- | --- | --- |
| **Ubuntu 24.04 x64** (`linux-lab --runtime-session --duration-ms 5000`) | `5.34 s` (`5,019 ms` loop, `148` polls) | `0.32 s` + `0.39 s` (`13%` VM CPU) | **`13,820 KiB`** (`13.50 MiB`, `0` swaps) | `2.18 ms` (`2,184 µs`) | **`PASS`** (`1,228 ms`, `stop_us=2,265 µs`) |
| **Ubuntu 24.04 ARM64** (`linux-lab --runtime-session --duration-ms 5000`) | `5.25 s` (`5,036 ms` loop, `139` polls) | `0.31 s` + `0.44 s` (`14%` VM CPU) | **`11,852 KiB`** (`11.57 MiB`, `0` swaps) | `2.09 ms` (`2,092 µs`) | **`PASS`** (`1,232 ms`, `stop_us=2,758 µs`) |

### 4B. `--release` Sustained 25K Stress (`sustained_stress_25k`: 25,000 events, 500 switches, 2,500-node tree) & `perf_qualification` vs macOS/Windows

> **Measurement scope**: Automated in-process `NativeReaderRuntime` pipeline latency (`--release`) under identical synthetic EN/HE/RU workload contracts. Not speaker onset latency.

| Metric | **Linux x64** (`ubuntu-24.04`, CI `52630050652`) | **Linux ARM64** (`ubuntu-24.04-arm`, CI `52630050652`) | macOS ARM64 (Ledger `2026-12-29`) | Windows 11 ARM64 VM (Ledger `2026-12-29`) |
| --- | --- | --- | --- | --- |
| Cold focus→plan (`p50` / `p95` / `max`) | **`5 / 11 / 27 µs`** | **`6 / 9 / 32 µs`** | `5 / 8 / — µs` | `6 / 16 / — µs` |
| Warm focus→plan (`p50` / `p95` / `p99` / `max`) | **`5 / 5 / 6 / 53 µs`** | **`6 / 7 / 7 / 43 µs`** | `5 / 5 / 5 / — µs` | `5 / 6 / 6 / — µs` |
| App A↔B switch (`p50` / `p95`) | **`2 / 3 µs`** | **`3 / 3 µs`** | `2 / 3 µs` | `3 / 3 µs` |
| 2,500-node virtualized tree load | **`1,240 µs`** | **`1,158 µs`** | `754 µs` | `1,093 µs` |
| Interrupt / Normal Stop / Emergency Stop | **`0 / 3 / 3 µs`** | **`0 / 5 / 3 µs`** | `— / 3 / 2 µs` | `— / 3 / 8 µs` |
| Total 25K sustained duration | **`147 ms`** | **`180 ms`** | `140 ms` | `156 ms` |
| Leaked subscriptions / stuck leases | **`0` / `0`** | **`0` / `0`** | `0` / `0` | `0` / `0` |
| `perf_qualification`: `event_to_plan_queue` (2,000) | **`4 / 4 / 5 µs`** (`max 26 µs`, `dropped 0`) | **`5 / 5 / 5 µs`** (`max 27 µs`, `dropped 0`) | `8 / 9 / 9 µs` | `4 / 4 / 7 µs` |
| `perf_qualification`: `mixed_language_routing` (1,500 / 6,000 switches) | **`6 / 6 / 9 µs`** (`max 19 µs`) | **`8 / 8 / 10 µs`** (`max 13 µs`) | `8 / 9 / 10 µs` | `6 / 7 / 15 µs` |
| `perf_qualification`: `keyboard_focus_interrupt` (2,000) | **`2 / 2 / 3 µs`** (`2,000` stale rejected) | **`2 / 2 / 2 µs`** (`2,000` stale rejected) | `2 / 2 / 2 µs` | `2 / 2 / 2 µs` |
| `perf_qualification`: `queue_saturation_and_disconnect` (10k + 50 cycles) | **`12 / 21 / 30 µs`** (`max_q=128`, `reattached=50`) | **`15 / 15 / 18 µs`** (`max_q=128`, `reattached=50`) | `16 / 17 / 18 µs` | `23 / 25 / 43 µs` |
| `native_qualification_lab` (9 suites) | **`9/9 PASS` (`0.00 s`)** | **`9/9 PASS` (`0.00 s`)** | `9/9 PASS` | `9/9 PASS` |

## 5. Wayland Compatibility Matrix & Honest Disposition

| Session / Compositor | AT-SPI2 Support | Keyboard Interception Contract | Portal / Notifications | Disposition |
| --- | --- | --- | --- | --- |
| **X11 (Xorg / Xvfb + EWMH WM)** | Supported (`org.a11y.Bus`) | Focus-bound fail-open XInput2 + 200 ms watchdog + lock-free emergency stop | N/A (direct X11 + D-Bus) | **GO for owner-supervised private-beta vertical slice** (x64 & ARM64) |
| **GNOME Shell / Mutter (Wayland)** | Supported (`AT-SPI2`) | Compositor-restricted (`org.freedesktop.a11y.KeyboardMonitor` allowlists Orca / requires compositor consent; third-party refused by default) | `Settings`, `Notification`, `GlobalShortcuts` (discrete shortcuts only) | **HOLD** — reader keyboard capture fails closed; ordinary input remains strictly fail-open |
| **KDE Plasma / KWin (Wayland)** | Supported (`AT-SPI2`) | Evolving (`KeyboardMonitor` not universally available for independent readers; `GlobalShortcuts` cannot drive dynamic single-key browse routing) | `Settings`, `Notification`, `GlobalShortcuts` | **HOLD** — reader keyboard capture fails closed; ordinary input remains strictly fail-open |
| **wlroots (Sway / Hyprland) & COSMIC** | Partial / app-dependent | Unsupported without privileged `/dev/uinput` (explicitly refused by AllAloud safety policy) | Varies by portal backend | **HOLD / Unsupported** for global keyboard interception |
| **Mixed Wayland + XWayland** | Supported across both | X11 grabs only see XWayland clients; native Wayland windows remain unguarded -> refused (never misclassified as pure X11) | Host Wayland compositor | **HOLD** — fails closed for reader capture, fail-open for ordinary input |

## 6. Portable Linux Qualification Archive Receipts (CI Run `52630050652`)

Both archives contain `okur`, `okur-ui`, `Launch-AllAloud-Linux-Private-Beta.sh`, `READ-ME-FIRST.txt`, `QUALIFICATION.md`, `BUILD.json`, `SOURCE_COMMIT`, `SHA256SUMS`, `AllAloud.png`, and `LICENSE`/`NOTICE`/vendored MIT notices; neither installs system-wide nor registers any autostart service.

| Artifact | Architecture | Verified Binary SHA-256 (`a9f84981`) | Automated Archive Checks |
| --- | --- | --- | --- |
| `private-beta-candidate-linux-ubuntu-24.04-a9f84981...` (`AllAloud-linux-private-beta-x64.tar.gz`) | Linux `x86_64` (`ELF64 0x003E`) | `okur`: `252aa0ccfa9a835b13c75e58dfe79f862f56afff6d65293cd7b5b3bcf558eec4`<br>`okur-ui`: `d9fa1c727d9911475299c11cc69d9a6f1b56a201ee033240f51ca73bc6298380`<br>`linux-lab`: `4db8f1848ef61d20c7776aad6cd706294ada92ef16a00488449ff615bdb586cb` | Extract + `sha256sum -c SHA256SUMS` (13/13 OK) + `./okur doctor` + tamper refusal + clean `rm -rf` rollback **PASS** |
| `private-beta-candidate-linux-ubuntu-24.04-arm-a9f84981...` (`AllAloud-linux-private-beta-arm64.tar.gz`) | Linux `aarch64` (`ELF64 0x00B7`) | `okur`: `fa2b0851cf6e44356c1fecb06019d275d019e7904301082b72a90b40d690588c`<br>`okur-ui`: `3ddd11ea4957782cb5671d989d0e60eb863bc883865d3645d6cb87ee299ab44e`<br>`linux-lab`: `cee51bc8b6c983eb1539a908bc08f2b657718eba62a66bfd683c6d1451ac2c8e` | Extract + `sha256sum -c SHA256SUMS` (13/13 OK) + `./okur doctor` + tamper refusal + clean `rm -rf` rollback **PASS** |

## 7. Cross-Platform Requalification Confirmation

- **macOS Apple Silicon** (local hardware on `a9f84981` + hosted `macos-15` CI `52630050652`): `macos-lab --preflight` PASS, `macos-lab --qualify-multilingual-catalog` (`180` verified local voices, EN/HE/RU) PASS, `okur-macos-ui --headless-check` (`44` controls, `28` focusable, `0` unlabeled, `live_runtime_ok=true`) PASS, `native_qualification_lab` 9/9 PASS, hosted `macos-15` full build/Clippy/`AllAloud.app` staging PASS.
- **Windows x64 & ARM64** (hosted `windows-2025` & `windows-11-arm` CI `52630050652`): `check-sources.ps1`, `check-crate-layers.ps1`, `check-structure.ps1`, strict workspace Clippy, workspace tests, owned UIA `xa11y 0.17.2` subscription fixture, native PE binaries, and private-beta staging ALL PASS.
- **Unresolved Windows/macOS human gates preserved untouched**: macOS/Windows physical listening, global hooks, Windows x64 physical hardware, and signing/notarization remain explicitly open in [closed-beta-acceptance-ledger-20261229.md](closed-beta-acceptance-ledger-20261229.md).

## 8. Generalized Upstream `xa11y-linux 0.17.2` Gap Candidate (Not Submitted)

As documented in [linux-xa11y-capability-map-20261229.md](linux-xa11y-capability-map-20261229.md) §2, published `xa11y-linux = 0.17.2` (`src/events.rs:507,530,1524-1553` and `src/atspi.rs:1562-1615`) calls `Accessible.Name` and `Text.GetText(0, char_count)` even when `password == true` or `GetState` failed, and extracts `Object:TextChanged` `any_data` prior to sensitivity classification. AllAloud stays strictly on unmodified crates.io `0.17.2` and resolves this via minimal direct `zbus 5` pre-read-private adapters in `okur-linux`. Extending the drafted pre-read privacy RFC ([upstream-xa11y-privacy-metadata-proposal-20261229.md](upstream-xa11y-privacy-metadata-proposal-20261229.md)) with an AT-SPI2 opt-in metadata-only / pre-read policy warrants a small independent upstream contribution only upon explicit owner approval.

## 9. Concise Owner-Only Physical Linux Acceptance Checklist

Keep **Orca** available independently throughout; use only synthetic EN/HE/RU content and an isolated profile directory:

1. **Physical X11 Startup, Control Center & Uninstall (~4 min)**:
   - On an X11 desktop (`echo "$XDG_SESSION_TYPE"` -> `x11`) with `at-spi2-core`, GTK 4, and `speech-dispatcher` + `espeak-ng`, extract `AllAloud-linux-private-beta-{x64|arm64}.tar.gz`, verify `sha256sum -c SHA256SUMS`, and launch `./Launch-AllAloud-Linux-Private-Beta.sh --isolated-profile-new /tmp/aa-linux-beta`.
   - Confirm AllAloud starts **Off**, `Re-check` never auto-starts reading, Orca reads all GTK 4 Control Center controls cleanly (including high-contrast and large-text desktop settings), and `Apply`/`Cancel`/relaunch persist only inside `/tmp/aa-linux-beta`. Delete the extracted folder afterward to verify clean zero-residue removal.
2. **Human-Audible Multilingual Speech, Device Switch & Emergency Stop (~4 min)**:
   - Start a bounded session; listen through physical speakers/headphones to EN, HE, RU, and mixed-language text at custom rates/volumes; verify audible clarity, immediate `Control` interruption, audio output switching (speakers ↔ headphones), and instant `Stop` / `Emergency Stop` restoration.
3. **Physical Keyboard, IME, Browser, Chessboard & Orca Coexistence (~5 min)**:
   - Test ordinary text editing, IME composition, password field silence, `tests/fixtures/web-beta-fixture.html`, and `tests/fixtures/blindbase-chess.html` in Chromium/Firefox under X11; confirm fail-open ordinary typing on protected/unknown targets and clean handover back to Orca.
4. **Physical Wayland Honesty Check (~2 min)**:
   - On a Wayland session (GNOME Mutter or KDE KWin), run `./okur doctor` and launch Control Center; verify AllAloud clearly reports Wayland keyboard capture is **HOLD / unsupported**, refuses unsafe global capture, and leaves ordinary typing strictly fail-open.
