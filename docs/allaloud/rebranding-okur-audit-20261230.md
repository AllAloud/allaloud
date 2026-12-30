# Case-Insensitive `okur` Audit Ledger (Complete AllAloud Rebranding)

- **Date**: 2026-12-30
- **Branch**: `integration/xa11y-upstream`
- **OpenSpec Change**: `complete-allaloud-rebranding`
- **Audit Method**: Full case-insensitive scan (`"okur" in line.lower()`) across every tracked file (`git ls-files`) in the repository after renaming all 17 workspace crates, installed binaries, internal symbols, IPC names, window classes, registry keys, config/log paths, environment variables, CLI flags, settings keys, Fluent `.ftl` messages, build/ratchet scripts, CI workflows, packaging manifests, fixtures, and closed-beta onboarding guides.

## 1. Active Product Surface: ZERO Legacy `okur` References

The following active surfaces were audited and confirmed to contain **0** `okur` occurrences:
- Installed / packaged user-facing executables and process names:
  - macOS: `AllAloud.app` (`AllAloud` launcher + `allaloud-macos-ui` helper, bundle ID `org.allaloud.private-beta`)
  - Windows: `AllAloud.exe`, `AllAloudUI.exe`, `allaloud-sr.exe`, `allaloud-sr-no-uiaccess.exe`, `allaloud-setup.exe`, `allaloud-lab.exe`
  - Linux: `AllAloud`, `AllAloudUI`, `linux-lab`
- Cargo workspace manifests and lockfile: `Cargo.toml`, `Cargo.lock`, all 17 `crates/allaloud*/Cargo.toml` (keeping exact published crates.io `xa11y* = 0.17.2` across all 12 target/feature combinations).
- Active user-facing Fluent localization catalogs (`crates/allaloud-core/locales/en-US/*.ftl` message IDs, values, attributes, and variants — verified by `allaloud-core --test catalog`).
- Active Win32/GTK/AppKit UI crates (`crates/allaloud`, `crates/allaloud-ui`, `crates/allaloud-ui-model`, `crates/allaloud-macos`, `crates/allaloud-macos-ui`, `crates/allaloud-linux`, `crates/allaloud-runtime`, `crates/allaloud-language`, `crates/allaloud-model`, `crates/allaloud-setup`, `crates/allaloud-lab`, `crates/allaloud-speech-recorder`): zero active code/string/IPC/registry/window-class/env-var/CLI `okur` references.
- Build/ratchet/CI/packaging scripts: `.agents/crate-layers.json`, `.agents/structure-baseline.json`, `.agents/scripts/*`, `.github/workflows/*`, `packaging/msix/*`, `tests/packaging/*`, `tests/linux/*`, `tests/windows/*`, `tests/macos/*`.
- Closed-beta tester onboarding guides (`docs/allaloud/closed-beta-onboarding-guide.{md,txt,html}`) and invitation email drafts (`docs/allaloud/closed-beta-invitation-email.md`).

## 2. Explicit Justifications for Every Remaining Reference

Every remaining case-insensitive `okur` occurrence in the repository falls into one of four explicitly justified preservation categories:

### Category A — Legal Attribution & Upstream Provenance (Apache-2.0 / MIT Required)
| Path(s) | Scope | Explicit Justification |
|---|---|---|
| `LICENSE`, `NOTICE` | Legal notices | Apache-2.0 license and upstream copyright/attribution notice; MUST NOT be altered or stripped. |
| `crates/xa11y/` (5 files, 14 lines) | Historical vendored MIT baseline | Preserved MIT attribution and license notice (`crates/xa11y/LICENSE`) required by upstream license and `qualification.py` notice bundling. Not linked into production builds (12/12 `xa11y* = 0.17.2` crates.io registry only). |
| `docs/allaloud/licenses/` | Third-party license archive | Preserved historical/upstream license provenance notices. |
| `AGENTS.md:3`, `README.md:83`, `PRIVACY.md:5`, `assets/README.md:3`, `openspec/config.yaml:4`, `docs/allaloud/windows-validation.md:3` | Upstream provenance statements | Truthful Apache-2.0 continuation attribution pointing to upstream `https://github.com/monatis/okur` (commit `50fce381`) and explicitly noting AllAloud's independent visual identity and codebase continuation. |

### Category B — Frozen Reference Corpus & Minimal Read-Only Compatibility Seams
| Path(s) | Scope | Explicit Justification |
|---|---|---|
| `corpus/` (5,632 files, 16,614 lines) | Frozen captured JAWS/historical evidence, traces, snapshots, scenarios, live runs, `CORPUS_MANIFEST.json` | Reference corpus integrity rule (`AGENTS.md` and CI gate `git diff --exit-code origin/main..HEAD -- corpus`) strictly forbids hand-editing captured evidence or generated manifests. Zero bytes in `corpus/` were modified. |
| `crates/allaloud-corpus/src/scenario.rs:50-51` | `#[serde(default, rename = "okur_settings")] pub allaloud_settings` | Narrow deserialization compatibility seam required to read frozen `corpus/scenarios/*.json` files without mutating `corpus/`. |
| `crates/allaloud-corpus/src/live.rs` | Historical `provenance.reader == "okur"` acceptance, `"Okur" -> "AllAloud"` capture normalization, and frozen baseline notice | Narrow replay compatibility seam limited strictly to frozen `corpus/live/` captures (`provenance.reader == "okur"`) and `corpus/live/*-baseline.json` headers. Active engine parity (`parity.rs`) ONLY normalizes `"JAWS" -> "AllAloud"`, so any accidental `"Okur"` output from the live engine immediately fails parity. |
| `crates/allaloud-corpus/src/linux_replay.rs` | Historical `focus.app == "okur-ui"` -> `"AllAloudUI"` and `"Okur"` dialog-title mapping | Narrow replay compatibility seam allowing frozen `corpus/live/linux/*.trace.jsonl` AT-SPI captures (recorded when the GTK helper identified as `"okur-ui"`) to replay against the renamed engine without modifying `corpus/`. |
| `crates/allaloud-corpus/src/{manifest.rs,invariants.rs,parity.rs}` | Historical `cargo run --bin okur-lab` notice line acceptance in `check()` / `check_baseline()` | Narrow check-only compatibility seam allowing frozen `corpus/CORPUS_MANIFEST.json`, `corpus/invariants-baseline.json`, and `corpus/parity-baseline*.json` to verify every fixture SHA-256, scenario, violation, and parity step byte-for-byte without mutating `corpus/`. Newly generated baselines emit `allaloud-lab`. |

### Category C — Preserved Historical Documentation & Research Archives
| Path(s) | Scope | Explicit Justification |
|---|---|---|
| `docs/references/` (38 files), `docs/handoff/` (93 files), `docs/plans/` (57 files), `docs/backlog/` (9 files) | Historical upstream design docs, handoffs, and plans | Preserved verbatim as immutable historical record (`AGENTS.md`). |
| `docs/allaloud/audit.md`, `docs/allaloud/upstream-agents.md`, `docs/allaloud/feasibility.md`, dated checkpoint logs `docs/allaloud/*-2026122*.md` (17 files), historical checkpoint lines in `docs/allaloud/handoff.md` | Historical AllAloud audit and prior dated milestone logs | Historical evidence from pre-rename milestones; retained verbatim for traceability. |
| Comment-only doc links in `crates/allaloud-core/` (`locales/en-US/dialogs.ftl:472,629`, `locales/en-US/recognition.ftl:2`, `src/engine/screen_text.rs:2`, `src/recognized_file.rs:3`, `src/screen_model.rs:4`, `src/settings.rs:1084`, `src/ui/settings_tree.rs:5`) and `crates/allaloud-windows/` (`src/file_text.rs:3`, `src/ocr.rs:3`) | 10 comment lines referencing `docs/plans/2026-10-23-okur-cursor-screen-text.md` or `docs/references/okur-settings-redesign.md` | Comments only (never compiled into binaries, strings, or UI); kept verbatim so internal doc links remain valid against the preserved historical filenames. |
| `research/` (4 files), `skills/` (65 files), `.claude/skills/` (1 file) | Historical reference/lab skills and offline research oracle | Preserved historical artifacts; not shipped in AllAloud closed-beta binaries. |

### Category D — OpenSpec Change History
| Path(s) | Scope | Explicit Justification |
|---|---|---|
| `openspec/changes/*` (prior historical changes + `complete-allaloud-rebranding` mapping tables) | OpenSpec proposals and delta specs | Historical change records and the explicit legacy-to-new mapping table documenting what `complete-allaloud-rebranding` renamed. Active specs under `openspec/specs/` have been updated to `allaloud-*`. |

## 3. Permissions, Settings, and Privacy Re-Verification

- **macOS TCC Permissions**: `AllAloud.app` preserves `CFBundleIdentifier = org.allaloud.private-beta`, while the bundled helper binary inside `AllAloud.app/Contents/MacOS/` changed from `okur-macos-ui` to `allaloud-macos-ui`. Testers upgrading from an earlier pre-rename preview may be prompted for a one-time Accessibility / Input Monitoring re-authorization in macOS System Settings. Documented explicitly in `tests/packaging/MACOS-BETA-READ-ME-FIRST.txt` and `docs/allaloud/closed-beta-onboarding-guide.{md,txt,html}`.
- **Windows & Linux Profiles / Settings**: Default config/data/registry paths moved cleanly from `Okur` to `AllAloud` (`SOFTWARE\AllAloud`, `C:\Program Files\AllAloud`, `allaloud_allaloud_v1`, `allaloud.log`). Portable closed-beta launches remain in-memory by default or require explicit `--isolated-profile-new` / `-IsolatedProfileDir`. Any legacy `keyboard.okur_key` field in an older isolated profile is safely ignored and falls back to the safe default (`Insert`/`CapsLock`) without weakening fail-open, off-by-default, or password/Secure-Input privacy defaults.
