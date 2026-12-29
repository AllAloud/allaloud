## Why

While the macOS Apple Silicon and Windows 11 ARM64 private-beta candidates await owner-supervised human acceptance, Linux needs a comparable native, independently testable foundation on the exact same shared runtime (`NativeReaderRuntime`), multilingual speech owner (`MultilingualSpeechPipeline`), command planner, and 8-state Control Center (`CanonicalSettingsController`).

Linux production was originally deferred from the initial Windows/macOS closed beta in [roadmap.md](../../../docs/allaloud/roadmap.md), and the inherited `crates/okur-linux` driver still depended on deleted vendored `xa11y 0.15.2` APIs and legacy global X11 hooks rather than unmodified published crates.io `xa11y* = 0.17.2` and AllAloud's newer fail-open, pre-read-private unified runtime. The owner now authorizes this separate Linux foundation and supervised private-beta milestone while preserving all unresolved Windows and macOS human acceptance gates untouched.

## What Changes

- **Upstream-first AT-SPI2 & `xa11y-linux 0.17.2` integration (ADR 001)**:
  - Keep the production workspace strictly pinned to unmodified published crates.io `xa11y`, `xa11y-core`, `xa11y-windows`, `xa11y-macos`, `xa11y-linux = 0.17.2`.
  - Audit `okur-linux`, `okur-linux-model`, `okur-ui/src/gtk.rs`, and `skills/linux-lab/`, documenting reusable vs obsolete vendored code, an evidence-backed `xa11y-linux 0.17.2` capability & pre-read privacy audit, and a minimal upstream RFC extension for AT-SPI2 pre-read sensitivity (without forking or submitting an unapproved upstream PR).
  - Replace obsolete vendored `xa11y_linux::atspi_*` calls with minimal direct in-process AT-SPI2 D-Bus adapters (`zbus 5`) enforcing two-phase pre-read privacy classification before any content getter (`Name`, `Description`, `Text.GetText`, `Value.CurrentValue`) runs.
- **Unified `NativeReaderRuntime` on Linux**:
  - Connect Linux directly to the single shared `NativeReaderRuntime`, `DailySessionLifecycle`, `SessionOwnerRegistry`, `SessionGate`, `ScreenReaderEngine`, and `MultilingualSpeechPipeline` — no separate legacy screen reader stack.
  - Implement `LinuxForegroundDiscovery` (X11 EWMH + `/proc/<pid>/stat` launch-epoch incarnation + session/Wayland detection), `LinuxPerAppSubscriptions` (per-PID sender-scoped zero-value metadata-only AT-SPI2 D-Bus subscriptions with bounded drop accounting and disconnect/reattach recovery), `LinuxInputSafety` (focus-bound fail-open `X11InputAuthority`), and `AtspiSemanticActions` (`GrabFocus`, `DoAction`, `SetCaretOffset`, `SelectChild`, `SetCurrentValue`).
- **Safe X11 keyboard integration & honest Wayland assessment**:
  - Implement a focus-bound fail-open X11 XInput2 scoped hook with independent lock-free emergency stop, 200 ms replay watchdog, fallback keyboard pass-through, and verified cleanup on graceful stop, worker wedge, and `SIGKILL` forced termination.
  - Assess Wayland separately across GNOME/Mutter, KDE/KWin, wlroots (Sway/Hyprland), COSMIC, and `xdg-desktop-portal` (`GlobalShortcuts`, `Settings`, `Notification`, `RemoteDesktop`), failing closed for unsafe global interception while keeping ordinary keyboard input fail-open.
- **Modernized Speech Dispatcher / SSIP single speech owner**:
  - Add `Provider::LinuxSpeechDispatcher` to `okur-core` and offline voice availability classification (`espeak-ng`, `flite`, `pico`, `rhvoice`, `piper`; refusing remote/online/dummy voices) to `okur-runtime`.
  - Implement `LinuxSpeechDispatcherSink` (`NativeSpeechSink`) supporting EN/HE/RU and mixed-language routing, rate/volume verification, missing-voice local fallback, priority/interruption, bounded transport timeouts, malformed reply rejection, Speech Dispatcher disconnect/restart recovery, PulseAudio sink-change recovery, and an isolated PulseAudio null-sink PCM monitor capture mode that explicitly separates SSIP notifications from observed PCM and never claims human-heard acoustic onset.
- **Native GTK 4 AllAloud Control Center & portable qualification package**:
  - Wire `okur control-center` / `okur settings-preview` / `okur doctor` on Linux to the shared 8-state `CanonicalSettingsController`, persistent `LinuxLiveRuntimeControl` (strictly Off by default, wedged-worker `<300ms` emergency stop), and existing GTK 4 `okur-ui` helper (accessible labels, scroll viewport, high-contrast/large-text respect, focus restoration, zero auto-start or system-wide install).
  - Add owned synthetic GTK 4 & browser fixtures (including password canaries, menus, tables, trees, live regions, and the 64-square chessboard), hosted Ubuntu 24.04 x64 (and ARM64 if available) Xvfb/D-Bus/AT-SPI2/Speech Dispatcher qualification + 25k `--release` stress receipts, and a reproducible portable Linux private-beta qualification package (`qualification.py linux-beta`) with ELF header checks, `SHA256SUMS`, tamper refusal, and clean rollback.

## Capabilities

### New Capabilities
- `linux-private-beta`: Independently testable Linux native foundation (X11 + AT-SPI2 + Speech Dispatcher + GTK 4 Control Center + Wayland compatibility assessment + portable private-beta qualification package) wired to AllAloud's single shared runtime.

### Modified Capabilities
- `linux-accessibility`: Preserved baseline; extended via `linux-private-beta` without waiving existing Windows/macOS acceptance gates or corpus/registry invariants.

## Impact

- Affected crates: `okur-core` (`Provider::LinuxSpeechDispatcher`), `okur-runtime` (Linux SSIP availability classifier), `okur-linux-model` (SSIP parsing, AT-SPI pre-read privacy classifier, X11/Wayland capability model), `okur-linux` (native AT-SPI2/X11/SSIP/Wayland adapters and `linux-lab` binary), `okur-ui` (GTK 4 Control Center accessibility & scroll polish), `okur` (Linux Control Center, doctor, and runtime CLI subcommands).
- Affected tests/CI/packaging: `tests/linux/`, `tests/packaging/`, `.github/workflows/xa11y-foundation.yml`, and `docs/allaloud/` architecture/audit/handoff records.
- Non-goals: No public release, no merge to `main`, no Wayland private-beta claim without compositor-authorized global keyboard support, no root/`uinput`/system-wide install or autostart, no touching `old-pc`/OpenDesk/Windows VM, and no weakening of macOS/Windows qualification or human acceptance gates.
