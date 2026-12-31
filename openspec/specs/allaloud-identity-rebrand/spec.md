# allaloud-identity-rebrand Specification

## Purpose
Defines consistent AllAloud product, crate, binary, UI, IPC, and packaging naming while preserving required upstream legal notices and unmodified frozen corpus evidence.

## Requirements

### Requirement: Consistent AllAloud Product Identity Across Active Codebase, Binaries, Packaging, and Onboarding
All active workspace crates (`crates/allaloud*`), installed executables and process names (`AllAloud.app` with `AllAloud`/`allaloud-macos-ui` on macOS; `AllAloud.exe` and `AllAloudUI.exe` on Windows; `AllAloud` and `AllAloudUI` on Linux), manifests, IPC endpoints, Windows registry/Ease-of-Access keys, configuration paths, environment variables (`ALLALOUD_*`), Fluent localization catalogs, build/CI scripts, packaging archives, onboarding guides, and closed-beta invitation emails MUST consistently use `AllAloud` / `allaloud` branding with zero unnecessary legacy `okur` aliases.

#### Scenario: Installed artifacts and active code present exclusively as AllAloud while preserving legal and frozen historical attribution
- **WHEN** the repository is audited case-insensitively for `okur` and the final `--release` closed-beta archives are extracted and launched on macOS Apple Silicon and Windows
- **THEN** installed products present as `AllAloud.app` and `AllAloud.exe` (+ `AllAloudUI.exe`), with zero legacy `Okur`/`okur` strings in user-visible UI, process names, localization messages, active manifests, onboarding guides, or invitation emails
- **AND** every remaining `okur` reference in the repository is explicitly accounted for in the rebranding audit ledger as preserved legal attribution, frozen captured `corpus/` evidence, historical documentation/plan/audit records, or external upstream notice
- **AND** Git history, `LICENSE`, `NOTICE`, third-party credits, and frozen `corpus/` evidence remain untouched.

### Requirement: Safe Permission and Settings Transition During Rebranding
Rebranding binary, bundle, registry, or settings identifiers MUST NOT weaken Off-by-default launch, fail-open keyboard safety, pre-read password privacy, or isolated profile boundaries. Any required one-time permission re-authorization (such as macOS TCC Accessibility / Input Monitoring after helper renaming) or settings key migration (`keyboard.allaloud_key`) MUST be explicitly documented for upgrading testers.

#### Scenario: Rebranded candidate passes full native, privacy, CI, and package qualification
- **WHEN** the renamed final candidate is qualified across macOS Apple Silicon, Windows 11 ARM64 VM, Windows x64 hosted CI, and Linux x64/ARM64 hosted CI
- **THEN** strict OpenSpec validation, `xa11y* = 0.17.2` registry checks, source/layer/structure ratchets, native AppKit/Chrome/WinForms/Edge/OneCore/Control Center labs, full 7/7 hosted CI, and renamed `--release` package extraction/checksum/headless smoke tests all pass before closed-beta sign-off.
