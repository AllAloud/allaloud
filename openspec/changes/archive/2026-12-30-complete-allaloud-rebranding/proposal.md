# Change: Complete AllAloud Rebranding Across Active Codebase, Binaries, Packaging, CI, and Closed-Beta Deliverables

## Why

The repository owner explicitly authorized completing the full product rebranding from legacy `Okur` to `AllAloud` prior to closed-beta distribution. Although earlier milestones introduced user-facing `AllAloud` Control Center titles and `AllAloud.app`, legacy `okur` names remained across Rust crates (`crates/okur*`), executable and process names (`okur.exe`, `okur-ui.exe`, `okur-macos-ui`), Windows manifests/registry/Ease-of-Access identifiers, IPC channels, environment variables, localization catalogs (`locales/en-US/*.ftl`), CI workflows, packaging scripts, and onboarding text.

Shipping a closed beta whose installed binaries, Task Manager / Activity Monitor processes, dialogs, or onboarding commands still say `okur` confuses blind and visually impaired testers and creates technical debt for future signing, permissions, and profile migration.

## What Changes

- **Rust Workspace Crates & Directories (`crates/okur*` -> `crates/allaloud*`)**:
  - Rename all 17 active workspace crates via `git mv` (`allaloud`, `allaloud-core`, `allaloud-runtime`, `allaloud-language`, `allaloud-model`, `allaloud-windows`, `allaloud-windows-model`, `allaloud-linux`, `allaloud-linux-model`, `allaloud-macos`, `allaloud-macos-ui`, `allaloud-ui`, `allaloud-ui-model`, `allaloud-corpus`, `allaloud-lab`, `allaloud-setup`, `allaloud-speech-recorder`) and regenerate `Cargo.lock` while preserving unmodified crates.io `xa11y* = 0.17.2` (ADR 001).
- **Installed Binaries & Process Names**:
  - macOS: `AllAloud.app` (`CFBundleIdentifier = org.allaloud.private-beta`, executable `AllAloud`, helper `allaloud-macos-ui`).
  - Windows: `AllAloud.exe` (primary reader/CLI), `AllAloudUI.exe` (Win32 `#32770` Control Center helper), `AllAloud-sr.exe`, `AllAloud-sr-no-uiaccess.exe`, `allaloud-setup.exe`.
  - Linux: `AllAloud` (primary reader/CLI) and `AllAloudUI` (GTK 4 Control Center helper).
  - Labs: `allaloud-lab`, `allaloud-lab-keys`, `allaloud-lab-notify-probe`, `macos-lab`, `linux-lab`.
- **Internal Modules, IPC, Registry, Config Paths, Env Vars & Localization**:
  - Rename internal symbols (`OkurKey` -> `AllAloudKey`, `OkurCursor` -> `AllAloudCursor`, `OkurPlace` -> `AllAloudPlace`, `OkurWindow` -> `AllAloudWindow`, `OkurMainWindow` -> `AllAloudMainWindow`, `OkurHighlight` -> `AllAloudHighlight`, `OkurSessionEnd` -> `AllAloudSessionEnd`), Windows registry/Ease-of-Access keys (`SOFTWARE\AllAloud`, `allaloud_allaloud_v1`), config/log directories (`AllAloud`, `allaloud.log`), environment variables (`ALLALOUD_*`), CLI flags (`--allaloud-key`), settings keys (`keyboard.allaloud_key`), and Fluent localization messages (`crates/allaloud-core/locales/en-US/*.ftl`) + `catalog.rs`/`literals.txt`.
  - Preserve strict compatibility with untouched frozen `corpus/` evidence JSONs (`#[serde(rename = "okur_settings")]` on frozen scenario schema; accepting historical `"okur"` alongside `"allaloud"` in `allaloud-corpus/src/live.rs` when replaying frozen captures) without modifying a single byte of `corpus/`.
- **Scripts, Structural Ratchets, Packaging, CI, Onboarding & Invitation Drafts**:
  - Update `.agents/crate-layers.json`, `.agents/structure-baseline.json`, `.agents/scripts/*`, `.github/workflows/*`, `packaging/msix/*`, `tests/packaging/*`, `tests/windows/*`, `tests/linux/*`, `tests/macos/*`, active `docs/allaloud/` guides, and English/Hebrew/Russian closed-beta invitation drafts exclusively to `AllAloud`.
- **Case-Insensitive Audit & Preserved Attribution**:
  - Preserve Git history, `LICENSE`, `NOTICE`, `crates/xa11y/LICENSE`, `docs/allaloud/licenses/`, frozen `corpus/`, and historical upstream plans/handoffs/references/audit logs.
  - Produce a complete case-insensitive audit ledger (`docs/allaloud/rebranding-okur-audit-20261230.md`) accounting for every remaining `okur` reference in the repository with explicit legal, historical, frozen-evidence, or external-upstream justification.
- **Full Re-Qualification**:
  - Re-run all local gates, real macOS Apple Silicon native/Chrome/AppKit labs, real Windows 11 ARM64 VM WinForms/Edge/OneCore/Control Center labs, `--release` benchmarks, full 7/7 hosted CI, and fresh renamed `--release` package verification before closed-beta sign-off.

## Impact

- Broad, owner-authorized active-codebase rename across all 17 crates, scripts, CI, packaging, localization, and active docs.
- Preserves unmodified crates.io `xa11y* = 0.17.2` (12/12 registry-only), zero `.unwrap()`/`.expect()`/`panic!`, exact structural ratchets (`neutral_platform_cfg == 0`, `platform_literals_in_core == 0`, `engine_app_references == 19`, `uia_outside_xa11y == 249`, `uia_relocated_bridge == 24`, `platform_cfg_sites == 1`), frozen `corpus/` integrity, Off-by-default launch, fail-open keyboard safety, pre-read privacy, and non-publication boundaries.
- **Permissions / Settings Note**: Testers upgrading from a pre-rename macOS preview (`okur-macos-ui`) may need a one-time macOS TCC Accessibility / Input Monitoring re-authorization for `AllAloud.app` (`allaloud-macos-ui`). Isolated profile folders never silently import or weaken privacy defaults; legacy `keyboard.okur_key` entries default safely.
