# Design — Linux Native Foundation & Supervised Private-Beta Milestone

## 1. Platform Boundaries & Crate Layering

All workspace boundaries enforced by `.agents/crate-layers.json` and `.agents/structure-baseline.json` are preserved without new forbidden dependencies or platform `cfg` leaks into neutral crates:

- **`okur-core` (neutral)**: Adds `Provider::LinuxSpeechDispatcher` (`"linux-speech-dispatcher"`). Zero platform APIs or `cfg` sites.
- **`okur-runtime` (neutral)**: Adds `classify_linux_ssip_availability` in `speech/multilingual/profile.rs`. Keeps `NativeReaderRuntime`, `DailySessionLifecycle`, `MultilingualSpeechPipeline`, and `CanonicalSettingsController` 100% platform-neutral.
- **`okur-linux-model` (neutral, portable)**: Houses pure data/policy logic tested on macOS, Windows, and Linux:
  - `privacy.rs`: Two-phase AT-SPI2 pre-read sensitivity classification (`Ordinary`, `Protected`, `Unknown`) failing closed on password roles (`40` / `"password text"`), password attributes (`text-input-type=password`, `input-type=password`, `protected=true`), `DEFUNCT` state, or missing/failed `GetRole`/`GetState` reads.
  - `session.rs`: X11 vs Wayland vs mixed XWayland vs headless detection, compositor identification (`GNOME/Mutter`, `KDE/KWin`, `wlroots/Sway`, `Hyprland`, `COSMIC`, `Weston`), and explicit fail-closed keyboard / fail-open ordinary input policy.
  - `ssip.rs`: Bounded SSIP line/reply parser, notification parser retaining `(msg_id, client_id)` for stale-callback rejection, and eSpeak NG / Speech Dispatcher locale normalization (`en`, `en-us`, `he`, `he-il`, `iw`, `ru`, `ru-ru`).
- **`okur-linux` (platform: Linux only)**: Direct in-process adapters using unmodified registry `xa11y-linux = 0.17.2`, `zbus = 5` (already in `Cargo.lock` via `xa11y-linux`), and `x11rb = 0.14`:
  - `atspi_bus.rs`: D-Bus accessibility bus client, `/proc/<pid>/stat` process incarnation (`launch_epoch_ms`), two-phase pre-read-safe focus/tree inspection, `AtspiSemanticActions`, and published `xa11y_linux::LinuxProvider` verification probes.
  - `atspi_events.rs`: Per-application sender-scoped metadata-only AT-SPI2 subscriptions (`RegisterEvent` + `AddMatch`) performing **zero** content reads inside event dispatch, with bounded non-blocking channel delivery and explicit disconnect/reattach detection.
  - `x11_safety.rs`: Lock-free atomic `X11InputAuthority`, EWMH `_NET_ACTIVE_WINDOW`/`_NET_WM_PID` foreground discovery, and focus-bound fail-open `X11ScopedKeyHook` with 200 ms replay watchdog and independent lock-free emergency stop.
  - `speech_ssip.rs`: `LinuxSpeechDispatcherSink` (`NativeSpeechSink`) with bounded socket timeouts, malformed reply rejection, reconnect/recovery, EN/HE/RU voice selection, SSIP priority/interruption, and optional isolated PulseAudio null-sink PCM monitor capture (`IsolatedPulseMonitor`) strictly distinct from `LiveAudible` and never mislabeling SSIP `701 BEGIN` as measured speaker audio.
  - `wayland_probe.rs`: Read-only D-Bus/portal/compositor capability inspector producing a structured Wayland compatibility assessment without requesting privileged access or bypassing compositor restrictions.
  - `runtime_adapter.rs`: `LinuxForegroundDiscovery`, `LinuxPerAppSubscriptions`, `LinuxInputSafety`, and `LinuxSpeechDispatcherSink` wiring directly into `NativeReaderRuntime`.
  - `bin/linux-lab.rs`: Controlled qualification harness for Xvfb/AT-SPI2/X11/SSIP/Wayland tests and 5-second ordinary session + forced-kill measurements.
- **`okur-ui` (program, GTK 4 on Linux)**: Reuses the existing GTK 4 `ToUi`/`FromUi` dialog renderer (`src/gtk.rs`), adding automatic `ScrolledWindow` wrapping for Control Center dialogs, explicit `AccessibleProperty::Label` & `AccessibleRelation::LabelledBy` on interactive widgets, and respecting system high-contrast and font-scaling settings.
- **`okur` (program)**: Adds `linux_control.rs` (`LinuxLiveRuntimeControl` + `okur control-center`, `okur settings-preview`, `okur doctor`, `okur qualify-multilingual-catalog`, `okur runtime-session`) mirroring Windows `settings_preview.rs` and macOS `live_runtime.rs`.

## 2. Pre-Read Privacy Architecture & `xa11y-linux 0.17.2` Gap

Audit of unmodified published `xa11y-linux-0.17.2` confirms:
- `src/events.rs:507,1524-1553`: `EventContext::dispatch` calls `build_event_snapshot` unconditionally on every signal, which invokes `get_name` and `get_value` (`org.a11y.atspi.Text.GetText(0, char_count)` / `Value.CurrentValue`) **even when `password == true` or `GetState` failed**, and extracts `Object:TextChanged` `any_data` before sensitivity checks.
- `src/atspi.rs:1562-1615`: `get_value()` / `get_text_content()` invoke `Text.GetText` without pre-read password or unknown-state gating.

Therefore, consistent with ADR 001:
1. AllAloud remains strictly on unmodified crates.io `xa11y* = 0.17.2` (verified by `.agents/scripts/check-xa11y-registry.py`).
2. Production Linux event subscriptions and sensitive-target reads use `okur-linux`'s direct pre-read-safe AT-SPI2 adapter (`atspi_events.rs` + `atspi_bus.rs`), which performs zero content reads in event callbacks and always classifies `GetRole` + `GetState` (+ non-value attributes if text-like) before touching `Name`/`Description`/`Text`/`Value`.
3. Published `xa11y-linux 0.17.2` `LinuxProvider` is verified live on non-sensitive owned synthetic fixtures to keep upstream compatibility continuously tested, and the AT-SPI2 pre-read privacy gap is documented as an independent upstream contribution candidate (not submitted without owner approval).

## 3. Failure Modes, Fail-Open Safety & Performance Budgets

- **Keyboard fail-open**: `X11InputAuthority` starts revoked (`admitted=false`). Any unknown, protected, stale, disconnected, or Wayland surface forces fail-open (`XIAllowEvents(REPLAY_DEVICE)` / pass-through). `emergency_stop()` flips lock-free atomics and retires `SessionGate` in `<300ms` even under a 600 ms wedged worker teardown. `SIGKILL` causes the X server to drop all client grabs immediately.
- **Bounded queues & memory**: Event ingress capped at 128; speech queue capped at 64 parent utterances; SSIP replies bounded by line count and socket timeouts (`<= 2s`); document tree reads bounded (default 2,500 nodes); zero `.unwrap()`, `.expect()`, or panicking macros across workspace crates.
- **Performance targets**: Measure `--release` `sustained_stress_25k` (25k events, 500 app switches, 2,500-node tree) and 5-second Xvfb native session CPU/MaxRSS/stop latency on Linux x64 (and ARM64 if hosted runner available), explicitly tagged as isolated Xvfb/VM measurements rather than physical desktop behavior.
- **Licensing**: AllAloud code remains Apache-2.0; upstream `xa11y*` remains MIT with preserved LICENSE/NOTICE files in portable archives.
