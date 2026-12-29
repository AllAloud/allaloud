# Autonomous Native Runtime Convergence & Qualification Receipt — 2026-12-29

- **Repository / Branch**: `AllAloud/allaloud` / `integration/xa11y-upstream`
- **Base synchronized revision**: `42c5eb67273aa22a929ad8a98fc2eb2162081998` (CI run [52449131687](https://github.com/AllAloud/allaloud/actions/runs/52449131687) 5/5 green, `xa11y* = 0.17.2` registry-only)
- **Safety invariant**: Zero unsolicited audio output, zero live global keyboard hooks/taps, zero foreground focus theft, zero mutation of production settings or incumbent screen readers (VoiceOver / JAWS 2027). All live hardware tests below were strictly non-audio, non-hook, and scoped to explicitly owned synthetic fixtures or marker-guarded disposable directories.

## 1. Implemented Convergence Architecture

1. **End-to-End Multilingual Speech Pipeline & Native Catalog Adapters**:
   - **Shared runtime (`crates/okur-runtime/src/speech/multilingual/{profile.rs, pipeline.rs}`)**:
     - Added `OwnedCatalogVoice`, provider availability classifiers (`classify_macos_avspeech_availability`, `classify_windows_onecore_availability`, `classify_windows_sapi5_availability` — explicitly marking Windows `NaturalVoiceEnumerator\Edge-*` / `Online (Natural)` endpoints `Availability::RemoteOnly`), and `resolve_with_safe_fallback` (explicit non-silent `VoiceFallbackNotice` fallback to a verified local voice when a selected voice disappears, never selecting a remote-only voice).
     - Added single speech-owner `MultilingualSpeechPipeline<S: NativeSpeechSink>` driving `okur-language` (`DocumentPlanner` / `DocumentSession` / `SpeechFence`), preserving exact UTF-8/scalar/UTF-16 ordering and neutral punctuation/digits, applying per-language rates and profile volume with strict readback verification, rejecting protected/unknown content before planning, and rejecting late/stale native callbacks after interruption, profile reload, or app switch.
     - Added deterministic `FakeNativeSynthesizer` with 5 automated regression suites covering exact mixed EN/HE/RU reconstruction, disappeared & Edge `RemoteOnly` fallback, stale callbacks after interrupt/reload/switch, protected refusal, readback mismatch faults, and bounded Say All handoff.
   - **macOS (`crates/okur-macos/src/{catalog.rs, reader_native.rs, session.rs, bin/macos-lab.rs}`)**:
     - Replaced ad-hoc script-run switching in `NativeSpeechDriver` with canonical `okur-language` planning (`plan_segments_for_resolution`), `start_from_settings`, `reload_settings`, per-utterance rate/volume readback dispatch, `--isolated-profile` (marker-guarded), and silent metadata-only `macos-lab --qualify-multilingual-catalog`.
   - **Windows (`crates/okur-windows/src/tts/{catalog.rs, verified.rs}`, `crates/okur/src/{cli.rs, preview.rs}`)**:
     - Added `enumerate_onecore_catalog` / `enumerate_sapi5_catalog` (strictly blocking `NaturalVoiceEnumerator\Edge-*` as `RemoteOnly`), canonical `okur-language` planning (`plan_windows_segments`), `VerifiedSapi5::{start_from_settings, reload_settings}` with per-language rate readback, `--isolated-profile` (marker-guarded), and silent `okur.exe qualify-multilingual-catalog`.
2. **Canonical Native Settings UI Integration (macOS AppKit + Windows Win32 `#32770`/UIA)**:
   - **Shared controller (`crates/okur-runtime/src/settings_controller.rs`)**:
     - Added `CanonicalIsolatedProfile` (marker `.allaloud-isolated-preview` + atomic exclusive single-owner lock `.allaloud-isolated.lock` + `ProfileLoadStatus::{Fresh, Loaded, CorruptPreserved}` + corrupt-file non-clobber) and `CanonicalSettingsController` exposing default local voice, rate, volume, punctuation, caps, multilingual mode (`Off` / `Metadata only` / `Automatic`), default/fallback language, EN/HE/RU local voices & independent rates, accessible availability/fallback status note, Reset to Defaults, Apply, Cancel, and Done over `ToUi`/`FromUi`.
   - **macOS (`crates/okur-macos-ui/src/{appkit.m, preview.rs, macos.rs, wire.rs}`, `build.rs`)**:
     - Added read-only `AVSpeechSynthesisVoice` enumeration (`aa_ui_list_voices`, linked against `AVFAudio`), wired `Preview` directly to `CanonicalSettingsController` + live local catalog, raised `MAX_OPTIONS` to 512 for 180+ local macOS voices, and added `okur-macos-ui --headless-check`.
   - **Windows (`crates/okur/src/{settings_preview.rs, cli.rs}`)**:
     - Added `okur.exe settings-preview [--isolated-profile-new <DIR> | --isolated-profile-reopen <DIR> | --headless-check]` driving `CanonicalSettingsController` + live Windows OneCore/SAPI 5 offline catalog into the existing native Win32 `#32770` `okur-ui.exe` helper (standard Win32 controls with native UIA names/roles and keyboard navigation).
3. **Multi-Application Daily-Use Lifecycle Foundation (`crates/okur-runtime/src/lifecycle.rs`)**:
   - Guarded OFF by default (`DailyLifecyclePolicy::opt_in_enabled == false`).
   - Explicit state machine: `Idle`, `Starting`, `Active`, `Suspended`, `Switching`, `Stopping`, `Failed`, and terminal `EmergencyRetirement`.
   - Single independent owner (`SessionOwnerRegistry` / `SessionOwnerLease`), separate `ForegroundDiscoveryPort`, `PerAppSubscriptionPort`, `InputSafetyPort`, and single `MultilingualSpeechPipeline` speech owner.
   - Enforces `xa11y` 0.17.2 privacy boundary (`EventSource::UpstreamXa11y` admitted ONLY for `EventPrivacyClass::MetadataInvalidation`; any content-bearing upstream event is refused immediately), bounded non-blocking queues (`128` events / `64` keys), 64-entry dual-adapter deduplication ring, sequence-gap & reorder detection, bounded provider disconnect reattachment, and 8 automated fault-injection suites.

## 2. Native Hardware Verification Matrix (Zero Audio / Zero Live Hooks)

| Target | Toolchain / OS | Automated Suites & Native Checks | Result |
|---|---|---|---|
| **macOS Apple Silicon** (`aarch64-apple-darwin`) | Rust `1.99.0`, macOS 27.2.1 (`arm64`) | Portable crates (`okur-core` 746+3 ign, `okur-model` 7, `okur-corpus` 65, `okur-windows-model` 88+1 ign, `okur-linux-model` 5, `okur-ui-model` 85, `okur-runtime` default 47, `okur-runtime --features multilingual-routing` 67 + `perf_qualification` 1, `research/portable-multilingual --release` 29), `okur-macos` 44, `okur-macos-ui` 11, `tests/packaging` 5, strict Clippy all-targets/all-features 0 warnings, `cargo fmt --all --check`, `check-xa11y-registry.py`, `openspec validate --all --strict` 21/21 | **PASS** |
| **macOS Native Non-Audio CLI** | `macos-lab`, `okur-macos-ui` | `--preflight` (`accessibility=true`, `input_monitoring=true`, `secure_input=false`); `--qualify-multilingual-catalog` (`passed=true`, `total=180`, `verified_local=180`, `en=41`, `he=1`, `ru=1`, `exact_reconstruction=true`, `disappeared_voice_safe_fallback=true`, `nonexistent_voice_refused=true`, `protected_refused=true`); `okur-macos-ui --headless-check` (`passed=true`, `local_voices=180`, `wire_ok=true`, `persist_ok=true`, `simultaneous_refused=true`, `corrupt_preserved=true`); unmarked profile & bad rate refused (`rc=2`); `AllAloudValidation.app` codesign verified | **PASS** |
| **Windows 11 ARM64 (Parallels VM)** (`aarch64-pc-windows-msvc`) | Rust `1.99.0`, Windows 11 `10.0.26300` (`0xAA64`), Session 1 Medium (`WinSta0\Default`, `uiAccess=false`) | `check-sources.ps1` + `check-crate-layers.ps1` + `check-structure.ps1` PASS; strict workspace Clippy (`--all-targets --all-features`) 0 warnings; `okur-windows --lib` 89+3 ign, `okur --lib` 26, `okur-macos-ui` 10, `okur-ui` 7, `okur-runtime --features multilingual-routing` 67 + `perf_qualification` 1; `xa11y` 0.17.2 owned UIA fixture subscription (`public_uia_subscription_observes_owned_fixture`) 1/1 PASS (0.78s) | **PASS** |
| **Windows 11 ARM64 Native Non-Audio CLI & Preflight** | `okur.exe` (`PE=0xAA64`), `okur-ui.exe` (`PE=0xAA64`) | `qualify-multilingual-catalog` (`passed=true`, `onecore_verified_local=6` [`en=3,he=1,ru=2`], `sapi5_verified_local=3`, `sapi5_remote_only_blocked=2`, `remote_voice_refused=true`, `onecore_rate/vol_readback=true`, `sapi5_rate/vol_readback=true`, `exact_reconstruction=true`, `disappeared_voice_safe_fallback=true`, `protected_refused=true`); `settings-preview --headless-check` (`passed=true`, `provider=windows-onecore`, `local_voices=6`, `sapi5_remote_only_blocked=2`, `persist/cancel/reset/simultaneous/unmarked/corrupt` all `true`); interactive benign preflight (`wrong-frame`, `hold-deadline`, `duplicate-owner`, `wrong-lease-stop`, `targeted-stop`, `bad-rate`, `unmarked-profile`, `SPI_GETSCREENREADER` unchanged `1==1`) | **PASS** |
| **Physical Windows x64** | Not physically present | Hosted `windows-2025` CI compilation, tests, `xa11y` 0.17.2 fixture, and x64 packaging only | **HOLD** (no physical x64 device) |

## 3. Automated In-Process Performance Qualification (`--release`, `perf_qualification.rs`)

> **Measurement scope**: Automated in-process pipeline latency (`event -> lifecycle -> okur-language plan -> verified fake sink queue`) on synthetic EN/HE/RU workloads. Does **NOT** represent acoustic/audible speech onset latency, which requires human-supervised audio verification.

| Benchmark Workload | Size | macOS Apple Silicon (`aarch64-apple-darwin`) | Windows 11 ARM64 VM (`aarch64-pc-windows-msvc`) | Bounded Invariants |
|---|---|---|---|---|
| `event_to_plan_queue` | 2,000 EN/HE/RU focus events | p50 **8 µs**, p95 **9 µs**, p99 **9 µs**, max 66 µs (16 ms) | p50 **4 µs**, p95 **4 µs**, p99 **7 µs**, max 174 µs (9 ms) | `max_queue_depth=1`, `dropped=0` |
| `mixed_language_routing` | 1,500 complex EN/HE/RU + combining/emoji/hints/literals (6,000 voice switches) | p50 **8 µs**, p95 **9 µs**, p99 **10 µs**, max 40 µs (14 ms) | p50 **6 µs**, p95 **7 µs**, p99 **15 µs**, max 53 µs (11 ms) | 100% exact byte-for-byte reconstruction |
| `keyboard_focus_interrupt` | 2,000 rapid echo + focus shift + interrupt + stale callback cycles | p50 **2 µs**, p95 **2 µs**, p99 **2 µs**, max 4 µs (5 ms) | p50 **2 µs**, p95 **2 µs**, p99 **2 µs**, max 20 µs (5 ms) | 2,000/2,000 stale callbacks rejected |
| `queue_saturation_and_disconnect` | 10,000 burst events + 50 disconnect/reattach cycles | p50 **16 µs**, p95 **17 µs**, p99 **18 µs**, max 18 µs | p50 **23 µs**, p95 **25 µs**, p99 **43 µs**, max 43 µs | `max_queue_depth=128`, `dropped=3,600`, `reattached=50/50` |
| `app_switch_and_retirement` | 1,500 `A->B->C->A` switches + 1,500 stale events | p50 **<1 µs**, p95 **<1 µs**, p99 **<1 µs**, max 1 µs | p50 **<1 µs**, p95 **<1 µs**, p99 **<1 µs**, max <1 µs | 1,500/1,500 stale rejected, 1,501 subscriptions retired |

## 4. Upstream `xa11y` Gap Note (No Fork Created)

All five `xa11y*` dependencies remain pinned to published registry `0.17.2` (`check-xa11y-registry.py` clean across all 4 target architectures × 3 feature modes). No fork was created. The remaining generic upstream capability gap for future owner-approved upstream contribution remains unchanged from [xa11y-subscription-0172-checkpoint.md](xa11y-subscription-0172-checkpoint.md): opt-in pre-acquisition protected-content / metadata-only event subscription policy in `xa11y-windows` IA2/UIA so value reads never occur before verifying password/protected states.

## 5. Remaining Owner-Supervised Live Checks Only

Everything that does not require live audio listening or global keyboard interception has been automatically qualified above. Remaining owner-supervised physical checks:
1. Audible verification of persisted `--isolated-profile` multilingual per-language rates (`EN`/`HE`/`RU`), volume readback, Say All + mid-utterance interruption, and Windows passive arrow navigation in TextEdit & Notepad (see [supervised-closed-beta-runsheet-20261229.md](supervised-closed-beta-runsheet-20261229.md)).
2. Brief manual keyboard/VoiceOver/JAWS check of the updated multilingual controls (Default voice, Language switching mode, EN/HE/RU voice + rate selectors, Availability status note, Reset to Defaults) inside `AllAloud Settings Preview.app` (macOS) and `okur.exe settings-preview --isolated-profile-new <DIR>` (Windows ARM64).
3. Physical Windows x64 hardware qualification (currently HOLD; hosted `windows-2025` CI only).
