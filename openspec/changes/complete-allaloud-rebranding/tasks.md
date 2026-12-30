## 1. OpenSpec & Inventory
- [x] 1.1 Audit case-insensitively for all `okur` occurrences across the repository and establish preservation boundaries for legal notices, frozen `corpus/`, and historical docs.
- [x] 1.2 Create and validate OpenSpec change `complete-allaloud-rebranding` with `openspec validate --all --strict`.

## 2. Workspace Crates, Binaries, Internal Symbols, IPC, Config & Localization
- [x] 2.1 Move all 17 workspace crate directories `crates/okur*` -> `crates/allaloud*` via `git mv`, rename manifests/binaries (`AllAloud`, `AllAloudUI`, `allaloud-macos-ui`, `allaloud-sr`, `allaloud-setup`, `allaloud-lab*`), update root & crate `Cargo.toml` files, and regenerate `Cargo.lock` preserving exact `xa11y* = 0.17.2`.
- [x] 2.2 Rename internal Rust/Objective-C/C symbols, imports, IPC names, window classes, registry/Ease-of-Access keys, config/log paths, environment variables (`ALLALOUD_*`), CLI flags (`--allaloud-key`), settings keys (`keyboard.allaloud_key`), Fluent `.ftl` localization messages, and `catalog.rs`/`literals.txt` (preserving minimal explicit frozen-`corpus/` compatibility seams in `allaloud-corpus`).

## 3. Build Scripts, Structural Ratchets, Packaging, CI & Active Docs
- [x] 3.1 Update `.agents/crate-layers.json`, `.agents/structure-baseline.json`, `.agents/scripts/*`, `.github/workflows/*`, `packaging/msix/*`, `tests/packaging/*`, `tests/windows/*`, `tests/linux/*`, `tests/macos/*`, and root `README.md` to `AllAloud` / `allaloud*`.
- [x] 3.2 Run a complete case-insensitive repository audit for every remaining `okur` reference and record explicit legal/historical/frozen-evidence justifications in `docs/allaloud/rebranding-okur-audit-20261230.md`.

## 4. Full Re-Qualification & Renamed Closed-Beta Deliverables
- [x] 4.1 Verify all local gates (`openspec validate --all --strict`, `check-xa11y-registry.py`, `test_qualification.py`, `cargo fmt --all --check`, strict all-target Clippy, source/layer/structure ratchets, full workspace & portable replay tests).
- [x] 4.2 Re-run native `--release` qualification and comparable benchmarks on macOS Apple Silicon (AppKit, Chrome, WebKit, Control Center) and Windows 11 ARM64 VM (WinForms, Edge, OneCore/SAPI 5, Control Center, cached UIA object review).
- [ ] 4.3 Push renamed final candidate to `integration/xa11y-upstream`, verify full **7/7 green** hosted CI (Windows x64/ARM64 `--release`, macOS ARM64 `--release`, Linux x64/ARM64 Xvfb, replay, integrity), and smoke-test the freshly built renamed `--release` packages (`AllAloud.app`, `AllAloud.exe` + `AllAloudUI.exe`).
- [ ] 4.4 Update screen-reader onboarding guides (`.txt`, `.html`, `.md`), draft English/Hebrew/Russian invitation emails (`docs/allaloud/closed-beta-invitation-email.md`) referencing exclusively renamed AllAloud packages/checksums and private distribution plan, and update `docs/allaloud/handoff.md` and `docs/allaloud/roadmap.md`.
