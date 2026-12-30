# Design: Complete AllAloud Rebranding

## 1. Crate, Binary, and Process Naming Map

| Legacy Crate / Path | New Crate / Path | Primary Executables |
|---|---|---|
| `crates/okur` | `crates/allaloud` | `AllAloud` (`AllAloud.exe` on Windows), `allaloud-sr`, `allaloud-sr-no-uiaccess` |
| `crates/okur-ui` | `crates/allaloud-ui` | `AllAloudUI` (`AllAloudUI.exe` on Windows) |
| `crates/okur-macos-ui` | `crates/allaloud-macos-ui` | `allaloud-macos-ui` (invoked by `AllAloud.app/Contents/MacOS/AllAloud`) |
| `crates/okur-core` | `crates/allaloud-core` | library |
| `crates/okur-runtime` | `crates/allaloud-runtime` | library |
| `crates/okur-language` | `crates/allaloud-language` | library |
| `crates/okur-model` | `crates/allaloud-model` | library |
| `crates/okur-windows` | `crates/allaloud-windows` | library |
| `crates/okur-windows-model` | `crates/allaloud-windows-model` | library |
| `crates/okur-linux` | `crates/allaloud-linux` | library + `linux-lab` |
| `crates/okur-linux-model` | `crates/allaloud-linux-model` | library |
| `crates/okur-macos` | `crates/allaloud-macos` | library + `macos-lab` |
| `crates/okur-ui-model` | `crates/allaloud-ui-model` | library |
| `crates/okur-corpus` | `crates/allaloud-corpus` | library |
| `crates/okur-lab` | `crates/allaloud-lab` | `allaloud-lab`, `allaloud-lab-keys`, `allaloud-lab-notify-probe` |
| `crates/okur-setup` | `crates/allaloud-setup` | `allaloud-setup` |
| `crates/okur-speech-recorder` | `crates/allaloud-speech-recorder` | `cdylib` + `rlib` |

## 2. Preservation Boundary (Zero History Rewrite, Zero Evidence Tampering)

The following paths are **explicitly preserved untouched** to obey Apache-2.0 attribution, third-party license rules, and CI reference-corpus integrity:
1. **Frozen captured evidence**: `corpus/` (114k+ captured JAWS/historical Okur traces, scenarios, evidence JSONs, snapshots, live runs).
2. **Legal & third-party notices**: `LICENSE`, `NOTICE`, `crates/xa11y/` (vendored MIT notice & historical baseline), `docs/allaloud/licenses/`.
3. **Historical records**: `docs/references/`, `docs/handoff/`, `docs/plans/`, `docs/backlog/`, `docs/allaloud/audit.md`, `docs/allaloud/upstream-agents.md`, dated historical checkpoint logs (`docs/allaloud/*-2026122*.md`), prior OpenSpec proposals (`openspec/changes/` other than active specs and `complete-allaloud-rebranding`), and historical research skills (`skills/jaws-reference/`, `skills/linux-lab/`, `research/`).

Inside `crates/allaloud-corpus/`, ONLY two narrow compatibility seams read frozen `corpus/` JSON keys without altering `corpus/`:
- `Scenario` deserializes frozen `"okur_settings"` via `#[serde(rename = "okur_settings")]` (with Rust field `allaloud_settings`).
- `live.rs` accepts `provenance.reader == "allaloud" || provenance.reader == "okur"` when replaying frozen `corpus/live/` captures.

Both seams are explicitly documented in `docs/allaloud/rebranding-okur-audit-20261230.md`.

## 3. Settings, Permissions, and Privacy Safety

- **No silent downgrade of privacy defaults**: AllAloud remains strictly Off by default, fail-open on passwords/Secure Input/UAC/unknown targets, and isolated from legacy user profiles.
- **macOS TCC Re-Authorization**: Renaming the macOS helper executable inside `AllAloud.app/Contents/MacOS/` from `okur-macos-ui` to `allaloud-macos-ui` (while keeping `CFBundleIdentifier = org.allaloud.private-beta`) may require a one-time Accessibility / Input Monitoring re-check for testers upgrading from a pre-rename preview. Documented explicitly in the onboarding guide, `READ-ME-FIRST.txt`, and handoff.
- **Windows / Linux Settings & Isolated Profiles**: Non-isolated config paths move from `Okur` to `AllAloud`; closed-beta portable launches continue using in-memory or explicit `--isolated-profile-new` / `-IsolatedProfileDir` profiles. Pre-rename `keyboard.okur_key` entries in older isolated TOML files are safely ignored (falling back to safe default `Insert`/`CapsLock`) rather than silently mutating or weakening settings.

## 4. Verification & Structural Ratchets

- Update `.agents/crate-layers.json`, `.agents/structure-baseline.json`, `.agents/scripts/check-structure.ps1`, `.agents/scripts/check-crate-layers.ps1`, `.agents/scripts/check-sources.ps1`, `.agents/scripts/verify-supervised-preview.ps1`, and `.github/workflows/*.yml` so all structural ratchets remain **exact** (`neutral_platform_cfg == 0`, `platform_literals_in_core == 0`, `engine_app_references == 19`, `uia_outside_xa11y == 249`, `uia_relocated_bridge == 24`, `platform_cfg_sites == 1`), `check-xa11y-registry.py` stays **12/12 `xa11y* = 0.17.2` registry-only**, and `crates/allaloud-core/tests/catalog.rs` passes 100% with zero `Okur` words in active Fluent catalogs or UI.
- Re-qualify the renamed final candidate across macOS Apple Silicon native/Chrome/AppKit labs, Windows 11 ARM64 VM WinForms/Edge/OneCore/Control Center labs, full 7/7 hosted CI, fresh renamed `--release` packages (`AllAloud.app`, `AllAloud.exe` + `AllAloudUI.exe`), and verified onboarding + EN/HE/RU email drafts.
