## ADDED Requirements

### Requirement: Upstream-first Linux AT-SPI2 foundation and pre-read privacy
The Linux native reader SHALL depend on unmodified published crates.io `xa11y* = 0.17.2` per ADR 001 and SHALL enforce verified two-phase pre-read sensitivity classification before acquiring `Name`, `Description`, `Text`, or `Value` from any AT-SPI2 object.

#### Scenario: Protected or unknown AT-SPI2 control refuses content reads
- **WHEN** an owned GTK 4 or browser fixture focuses a password entry (`ATSPI_ROLE_PASSWORD_TEXT` / `"password text"` / password input attribute) or an object whose `GetRole`/`GetState` fails or reports `DEFUNCT`
- **THEN** zero content getters (`Name`, `Description`, `Text.GetText`, `Value.CurrentValue`) are executed, input authority immediately revokes fail-open, reading context clears, and zero secret canary bytes enter logs, caches, or speech output.

#### Scenario: Per-application metadata-only subscription lifecycle
- **WHEN** the unified `NativeReaderRuntime` attaches to an owned application, switches between apps A and B, or experiences a D-Bus disconnect or process exit/PID reuse
- **THEN** per-application AT-SPI2 subscriptions are explicitly acquired and boundedly retired with zero leaked subscriptions, stale-epoch events are rejected, and D-Bus disconnect/reattach recovers safely without hanging.

### Requirement: Safe focus-bound X11 keyboard integration and honest Wayland compatibility
The Linux X11 keyboard path SHALL implement the verified command contract under focus-bound fail-open authority with an independent lock-free emergency stop and replay watchdog; Wayland SHALL be assessed honestly per compositor and SHALL fail closed for unsafe global keyboard interception while keeping ordinary input fail-open.

#### Scenario: X11 fail-open, watchdog, and forced-termination cleanup under isolated Xvfb
- **WHEN** synthetic keys are dispatched inside a controlled isolated Xvfb test display to admitted ordinary controls, protected/unknown controls, a wedged handler, or after graceful shutdown or `SIGKILL`
- **THEN** admitted reading commands execute per the shared contract, protected/unknown/emergency-stopped targets pass keys straight through fail-open, the watchdog replays unanswered keys within bounded time, and graceful stop or `SIGKILL` leaves zero lingering X11 grabs.

#### Scenario: Wayland session capability detection and safe refusal
- **WHEN** AllAloud inspects a Wayland or mixed Wayland+XWayland session without an authorized compositor keyboard-monitor channel
- **THEN** AllAloud reports truthful GNOME/KDE/wlroots/portal capability status, refuses unsafe global X11 interception, keeps ordinary desktop keyboard input fail-open, and does not claim Wayland private-beta readiness from X11 test passes.

### Requirement: Modernized Speech Dispatcher single speech owner and truthful delivery telemetry
The Linux speech path SHALL route all utterances through the single shared `MultilingualSpeechPipeline` over Speech Dispatcher (SSIP) with verified offline local voices (e.g. eSpeak NG), EN/HE/RU routing, recovery, and explicit separation of SSIP notifications, isolated PCM capture, and unverified speaker acoustics.

#### Scenario: Offline EN/HE/RU speech, isolated monitor capture, and fault recovery
- **WHEN** EN, HE, RU, and mixed-language utterances are submitted to Speech Dispatcher routed to an isolated PulseAudio null sink, including rate/volume updates, missing-voice fallback, online-voice refusal, `CANCEL self` interruption, malformed replies, Speech Dispatcher restart, and null-sink device switching
- **THEN** verified offline voices render non-silent isolated PCM frames (`human_audible_verified=false`), SSIP `701 BEGIN` notifications are reported separately from observed PCM and never labeled as speaker onset, cancellation and recovery succeed within bounded timeouts, and no unsolicited audible speech is emitted.

### Requirement: Native GTK 4 AllAloud Control Center and portable Linux qualification package
The Linux Control Center SHALL reuse `CanonicalSettingsController` (8-state model) and the native GTK 4 `okur-ui` helper starting strictly Off by default, and Linux private-beta staging SHALL produce a verified portable archive without system-wide installation or auto-start.

#### Scenario: Accessible GTK 4 Control Center and wedged emergency stop
- **WHEN** `okur control-center` launches with GTK 4 `okur-ui` under Xvfb and via `--headless-check`
- **THEN** AllAloud starts Off by default, `Re-check Permissions & Voices` never auto-starts reading, every focusable GTK 4 control exposes a non-empty accessible label over AT-SPI2, Apply persists only to marker-guarded isolated profiles (refusing unmarked paths and preserving corrupt TOML), and `emergency_stop()` restores fail-open within `<300ms` even when worker teardown wedges for 600 ms.

#### Scenario: Reproducible portable Linux package and clean rollback
- **WHEN** `tests/packaging/qualification.py linux-beta` stages native `okur` and `okur-ui` ELF binaries for x64 (and ARM64 where available)
- **THEN** ELF architecture verification, `SHA256SUMS` sealing, extraction verification, startup/shutdown check, tamper refusal, and clean folder deletion rollback all pass without modifying system services or installing autostart entries.
