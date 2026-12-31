# AllAloud Closed-Beta Private Distribution Manifest — 2026-12-31

> [!CAUTION]
> **PRIVATE STAGING MANIFEST — NOT A PUBLIC RELEASE.**
> Do not publish a public GitHub Release, upload to public buckets, grant tester access, or send invitation emails without explicit owner authorization.

## 1. Current Qualified Executable Candidate (`76f8c68c`)

- **Executable candidate SHA**: `76f8c68cdcdbac437f5a16a40769de2aeaa44e0e` (branch `integration/xa11y-upstream`)
- **Same-commit hosted CI (7/7 green)**: https://github.com/AllAloud/allaloud/actions/runs/52878912839
- **Local immutable staging directory**: `dist/closed-beta-76f8c68c/` (untracked locally; `RELEASE-PACKAGES-SHA256SUMS.txt` included)
- **Dependency & corpus integrity**: unmodified crates.io `xa11y* = 0.17.2` (12/12 targets), `corpus/` zero diff against `origin/main`, zero `okur*` filenames inside any archive.

| Platform | Archive Filename | Size | Inner Archive SHA-256 | Owner-Only CI Artifact (30-day staging) | Verification Performed | Signing Status |
|---|---|---|---|---|---|---|
| macOS Apple Silicon (ARM64) | `AllAloud-macos-private-beta-arm64-release.zip` | 3.7 MB | `1b7addbe9ff2dd0b554273d9b85e1e48e465d0d07100f5a1fc57f60c2af2de68` | `18294533372` (`sha256:1565d212...`) | `SHA256SUMS` 15/15 OK; `codesign --verify --strict --deep` OK; packaged `allaloud-macos-ui --headless-check` PASS (`180` voices, `46/30/0`, `elements_a11y_passed`, `find_a11y_passed`) | Ad-hoc signed (not Developer ID signed or notarized) |
| Windows 11 (ARM64) | `AllAloud-windows-private-beta-arm64-release.zip` | 5.2 MB | `650c8e36718dc370abe92eaea7d58c6483a88e292c4e36cafd0b91dfa3b07b1e` | `18295310112` (`sha256:a65f20d5...`) | Extracted natively in Windows 11 ARM64 VM; `SHA256SUMS` 15/15 OK; packaged `AllAloud.exe control-center --headless-check` PASS (`6` local voices, `30/0`, `wedged_emergency_ok`) | Unsigned portable ZIP (SmartScreen warning expected) |
| Windows 11/10 (x64) | `AllAloud-windows-private-beta-x64-release.zip` | 5.5 MB | `fd1d930133dfabe9f2c128d95d4e7d59f82510c5594aa544aece4e197cf94460` | `18293754346` (`sha256:60782667...`) | `SHA256SUMS` 15/15 OK; PE32+ x64 (`0x8664`) verified on `AllAloud.exe` & `AllAloudUI.exe`; hosted `windows-2025` build/tests PASS | Unsigned portable ZIP (physical Windows x64 hardware pending) |
| Linux X11 x64 / ARM64 (qualification candidates) | `private-beta-candidate-linux-ubuntu-24.04{,-arm}-76f8c68c...` | 85.9 MB / 76.2 MB | CI digests `sha256:d7c5e887...` / `sha256:e862df67...` | `18294587312` / `18295055575` | Hosted Ubuntu 24.04 x64 & ARM64 Xvfb + Chrome AT-SPI2 + GTK 4 + Speech Dispatcher + 25k stress PASS | Portable `.tar.gz` (physical Linux desktop/Orca/Wayland pending) |

## 2. Preserved Prior Candidates & Local Fallbacks

- **Retained local fallback (`8b5ff334e4b38121717a23f9661d7153bf4ad852`)**: kept untouched in `dist/closed-beta-8b5ff334/` (hosted CI [`52844535920`](https://github.com/AllAloud/allaloud/actions/runs/52844535920) **7/7 green**).
- **Retained local fallback (`6c11e3d4e4f23222da34c123b87508d95dc2f454`)**: kept untouched in `dist/closed-beta-6c11e3d4/` (hosted CI [`52818317446`](https://github.com/AllAloud/allaloud/actions/runs/52818317446) **7/7 green**).
- **Preserved intermediate candidate (`4fb19771c35a4c6fba4cbcc6f32c93863b10fe7e`)**: hosted CI [`52834381505`](https://github.com/AllAloud/allaloud/actions/runs/52834381505) **7/7 green**.

## 3. Private Tester-Accessible Distribution Options

Verified HTTP probes confirm:
1. GitHub Actions artifact links require an authenticated GitHub account (`307 -> 404` web / `401` API unauthenticated) — **evidence/staging only, NOT a satisfactory closed-beta distribution channel**.
2. `AllAloud/allaloud` is a **public** GitHub repository (`isPrivate: false`), so GitHub Releases would expose packages publicly (disallowed without owner authorization).

Recommended smallest private channels for owner execution when ready:
- **Option A (Simplest, zero cloud infra)**: Upload the 3 ZIPs + `RELEASE-PACKAGES-SHA256SUMS.txt` + `closed-beta-onboarding-guide.{txt,html}` from `dist/closed-beta-76f8c68c/` into a private **Google Drive / iCloud Drive / OneDrive** folder shared *view-only* specifically with invited tester email addresses.
- **Option B (Direct browser/curl HTTPS)**: Upload the same 5 files to a private **Cloudflare R2 or S3** bucket and generate time-bounded (e.g. 14-day) presigned HTTPS `GET` URLs per file.

Paste the three private download URLs into `[PRIVATE_LINK_MACOS_ARM64]`, `[PRIVATE_LINK_WINDOWS_X64]`, and `[PRIVATE_LINK_WINDOWS_ARM64]` in [closed-beta-invitation-email.md](closed-beta-invitation-email.md) only after owner approval.

## 4. Remaining Owner-Only Gates (HOLD for Public Release)

- Physical human-audible listening & voice intelligibility across English, Hebrew, and Russian (including per-language rate/volume switching and Say All).
- Physical Windows x64 hardware interactive verification (VM + hosted `windows-2025` verified; physical x64 pending).
- Real frontmost macOS Safari user-session verification (owned Apple `WKWebView` WebKit engine verified; owner's live Safari profile intentionally untouched).
- Physical Linux X11 desktop listening, IME, Orca coexistence, and Wayland compositor consent verification.
- Physical coexistence & clean handover with VoiceOver, NVDA, JAWS, and Orca.
- Apple Developer ID signing + notarization (macOS) and Authenticode code signing (Windows).
- Owner selection of private download hosting, invitation email approval, and `main` merge / public release authorization.
