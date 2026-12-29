## 1. Baseline, OpenSpec & Audit

- [x] 1.1 Continue `integration/xa11y-upstream` at or after `96e217375abb7f8b88bb6c47a8b2e21b71630322` after fetching origin; verify clean baseline and disk budget.
- [x] 1.2 Create and strictly validate `qualify-linux-native-foundation` OpenSpec change (`openspec validate --all --strict`) while preserving unresolved Windows/macOS human gates.
- [x] 1.3 Audit `okur-linux`, `okur-linux-model`, `okur-ui/src/gtk.rs`, `skills/linux-lab/`, and published crates.io `xa11y-linux = 0.17.2`; publish `docs/allaloud/linux-xa11y-capability-map-20261229.md` with pre-read privacy audit, upstream contribution candidate, and Wayland compatibility matrix.

## 2. Shared Contracts & Portable Linux Models

- [x] 2.1 Add `Provider::LinuxSpeechDispatcher` to `okur-core` and `classify_linux_ssip_availability` (offline local engines only; remote/online refused) to `okur-runtime`.
- [x] 2.2 Extend `okur-linux-model` with portable AT-SPI2 pre-read privacy classification (`privacy.rs`), X11/Wayland session & compositor capability matrix (`session.rs`), and hardened SSIP reply/voice/locale/notification parsing (`ssip.rs`) with full unit tests (97 passed).

## 3. Native Linux Runtime, AT-SPI2, X11 Safety & Wayland Assessment

- [x] 3.1 Implement `okur-linux` direct pre-read-safe AT-SPI2 bus adapter (`atspi_bus.rs`), zero-value per-app metadata subscriptions (`atspi_events.rs`), semantic actions (`GrabFocus`, `DoAction`, `SetCaretOffset`, `SelectChild`), and published `xa11y-linux 0.17.2` verification probes.
- [x] 3.2 Implement `X11InputAuthority` (lock-free atomic fail-open gate), EWMH + `/proc/<pid>/stat` incarnation foreground discovery, and scoped fail-open X11 XInput2 keyboard hook with 200 ms watchdog and independent emergency stop (`x11_safety.rs`).
- [x] 3.3 Implement read-only Wayland/portal/compositor capability probe (`wayland_probe.rs`) and wire `LinuxForegroundDiscovery`, `LinuxPerAppSubscriptions`, `LinuxInputSafety`, and `LinuxSpeechDispatcherSink` into the shared `NativeReaderRuntime` (`runtime_adapter.rs`).
- [x] 3.4 Replace obsolete vendored `xa11y_linux` calls in legacy `events.rs`, `actions.rs`, and `examples/` so the entire Linux workspace compiles cleanly under `--all-targets --all-features` with zero Clippy warnings and zero `.unwrap()`/`.expect()`/`panic!`.

## 4. Speech Dispatcher / SSIP Single Speech Owner

- [x] 4.1 Implement `LinuxSpeechDispatcherSink` (`NativeSpeechSink`) in `speech_ssip.rs` with bounded socket timeouts, malformed reply handling, disconnect/reconnect recovery, EN/HE/RU voice enumeration & fallback (`131` verified local eSpeak NG base voices), priority/interruption, PulseAudio device-change epoch recovery, and isolated null-sink PCM monitor capture (`human_audible_verified=false`).

## 5. Native GTK 4 AllAloud Control Center

- [x] 5.1 Polish `crates/okur-ui/src/gtk.rs` for tall Control Center dialogs (`ScrolledWindow`), explicit `AccessibleProperty::Label` / `AccessibleRelation::LabelledBy` on interactive widgets, high-contrast/large-text respect, and focus restoration (`199` live AT-SPI2 nodes, `25` focusable controls, `0` unlabeled).
- [x] 5.2 Add `crates/okur/src/linux_control.rs` (`LinuxLiveRuntimeControl` + `okur control-center`, `okur settings-preview`, `okur doctor`, `okur qualify-multilingual-catalog`) starting strictly Off by default, with live Apply reload, explicit Cancel button fix in `CanonicalSettingsController`, `<300ms` wedged-worker emergency stop, and `--headless-check`.

## 6. Real Linux Integration Fixtures, CI Qualification & Portable Packaging

- [x] 6.1 Add owned synthetic GTK 4 fixture (`tests/linux/gtk4_beta_fixture.py`: focus, edits, password canary, table/tree, menu, live status, 64-square chessboard), live Chrome browser privacy probe (`web-beta-fixture.html`), and isolated Xvfb/D-Bus/AT-SPI2/PulseAudio/SSIP qualification harness (`tests/linux/run-linux-qualification.sh` + `linux-lab` binary).
- [x] 6.2 Add `linux-beta` portable packaging (ELF64 header check, `SHA256SUMS`, `Launch-AllAloud-Linux-Private-Beta.sh`, `LINUX-BETA-READ-ME-FIRST.txt`, tamper refusal, clean rollback) to `tests/packaging/qualification.py` and unit tests in `tests/packaging/test_qualification.py` (9/9 passed).
- [x] 6.3 Add hosted Linux native qualification & packaging job(s) to `.github/workflows/xa11y-foundation.yml` (`ubuntu-24.04` x64 and `ubuntu-24.04-arm` ARM64), execute real Xvfb + AT-SPI2 + X11 + Speech Dispatcher + GTK 4 Control Center + 5s session + `SIGKILL` rollback + `--release` 25k stress tests (CI run `52630050652`, 7/7 green).

## 7. Cross-Platform Requalification, Receipts & Handoff

- [x] 7.1 Run `cargo fmt --all --check`, strict Clippy, workspace tests, `check-xa11y-registry.py`, `check-sources.ps1` / `check-crate-layers.ps1` / `check-structure.ps1`, `openspec validate --all --strict`, and requalify macOS/Windows CI (`52630050652`) + local macOS Apple Silicon checks.
- [x] 7.2 Publish exact Linux qualification & performance ledger (`docs/allaloud/linux-native-qualification-20261229.md`), update `roadmap.md`, `engineering-status.md`, and `handoff.md`, and list irreducible owner-only physical Linux / audible / Wayland / Orca coexistence checks.

## 8. Owner-Only Physical Linux Acceptance Gates (Irreducible Human / Physical-Hardware Checks)

- [ ] 8.1 Physical Linux X11 desktop interactive session, human-audible EN/HE/RU listening through real speakers/headphones, physical IME composition, and Orca coexistence / handover verification.
- [ ] 8.2 Physical Wayland compositor testing (GNOME Mutter 47+ `KeyboardMonitor` consent / KDE KWin / portal verification) once upstream/compositor consent path is available for independent screen readers.
