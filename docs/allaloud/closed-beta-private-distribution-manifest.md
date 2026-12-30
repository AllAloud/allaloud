# AllAloud Closed-Beta Private Distribution Manifest — 2026-12-30

> [!CAUTION]
> **PRIVATE STAGING MANIFEST — NOT A PUBLIC RELEASE.**
> Do not publish a public GitHub Release, upload to public buckets, grant tester access, or send invitation emails without explicit owner authorization.

## 1. Current Qualified Executable Candidate (`8b5ff334`)

- **Executable candidate SHA**: `8b5ff334e4b38121717a23f9661d7153bf4ad852` (branch `integration/xa11y-upstream`)
- **Same-commit hosted CI (7/7 green)**: https://github.com/AllAloud/allaloud/actions/runs/52844535920
- **Local immutable staging directory**: `dist/closed-beta-8b5ff334/` (untracked locally; `RELEASE-PACKAGES-SHA256SUMS.txt` included)
- **Dependency & corpus integrity**: unmodified crates.io `xa11y* = 0.17.2` (12/12 targets), `corpus/` zero diff against `origin/main`, zero `okur*` filenames inside any archive.

| Platform | Archive Filename | Size | Inner Archive SHA-256 | Owner-Only CI Artifact (30-day staging) | Verification Performed | Signing Status |
|---|---|---|---|---|---|---|
| macOS Apple Silicon (ARM64) | `AllAloud-macos-private-beta-arm64-release.zip` | 3.7 MB | `32b3d9a5da4ce0ff223b19293720385a4e745338fda8949c700c2ecf7f9e4efb` | `18279399741` (`sha256:c94cef3a...`) | `SHA256SUMS` 15/15 OK; `codesign --verify --strict --deep` OK; packaged `allaloud-macos-ui --headless-check` PASS (`180` voices, `46/30/0`, `elements_a11y_passed`, `find_a11y_passed`); isolated `6c11e3d4` upgrade/uninstall PASS | Ad-hoc signed (not Developer ID signed or notarized) |
| Windows 11 (ARM64) | `AllAloud-windows-private-beta-arm64-release.zip` | 5.2 MB | `2eb22654014ac2f39f4e3e2d5536dea5fd815f1c584926a18c1dfefade98a87e` | `18278829127` (`sha256:6fea9987...`) | Extracted natively in Windows 11 ARM64 VM; `SHA256SUMS` 15/15 OK; packaged `AllAloud.exe control-center --headless-check` PASS (`6` local voices, `30/0`, `wedged_emergency_ok`); isolated `6c11e3d4` upgrade/uninstall PASS | Unsigned portable ZIP (SmartScreen warning expected) |
| Windows 11/10 (x64) | `AllAloud-windows-private-beta-x64-release.zip` | 5.5 MB | `b505e513cf8793db6c5f725143b0a51d0c034b189bf706a98d62babe944e2196` | `18280651057` (`sha256:04a6de14...`) | `SHA256SUMS` 15/15 OK; PE32+ x64 (`0x8664`) verified on `AllAloud.exe` & `AllAloudUI.exe`; hosted `windows-2025` build/tests PASS | Unsigned portable ZIP (physical Windows x64 hardware pending) |

## 2. Preserved Prior Candidates & Fallback

- **Intermediate web/text navigation candidate (`4fb19771c35a4c6fba4cbcc6f32c93863b10fe7e`)**: hosted CI [`52834381505`](https://github.com/AllAloud/allaloud/actions/runs/52834381505) **7/7 green** (after rerunning two infrastructure-cancelled runners; artifacts `18277099209` macOS ARM64, `18276875910` Windows x64, `18276191759` Windows ARM64).
- **Retained local fallback (`6c11e3d4e4f23222da34c123b87508d95dc2f454`)**: kept untouched in `dist/closed-beta-6c11e3d4/` (hosted CI [`52818317446`](https://github.com/AllAloud/allaloud/actions/runs/52818317446) **7/7 green**).

## 3. Private Tester-Accessible Distribution Options

Verified HTTP probes confirm:
1. GitHub Actions artifact links require an authenticated GitHub account (`307 -> 404` web / `401` API unauthenticated) — **evidence/staging only, NOT a satisfactory closed-beta distribution channel**.
2. `AllAloud/allaloud` is a **public** GitHub repository (`isPrivate: false`), so GitHub Releases would expose packages publicly (disallowed without owner authorization).

Recommended smallest private channels for owner execution when ready:
- **Option A (Simplest, zero cloud infra)**: Upload the 3 ZIPs + `RELEASE-PACKAGES-SHA256SUMS.txt` + `closed-beta-onboarding-guide.{txt,html}` from `dist/closed-beta-8b5ff334/` into a private **Google Drive / iCloud Drive / OneDrive** folder shared *view-only* specifically with invited tester email addresses.
- **Option B (Direct browser/curl HTTPS)**: Upload the same 5 files to a private **Cloudflare R2 or S3** bucket and generate time-bounded (e.g. 14-day) presigned HTTPS `GET` URLs per file.

Paste the three private download URLs into `[PRIVATE_LINK_MACOS_ARM64]`, `[PRIVATE_LINK_WINDOWS_X64]`, and `[PRIVATE_LINK_WINDOWS_ARM64]` in [closed-beta-invitation-email.md](closed-beta-invitation-email.md) only after owner approval.

## 4. Remaining Owner-Only Gates (HOLD for Public Release)

- Physical human-audible listening & voice intelligibility across English, Hebrew, and Russian.
- Physical Windows x64 hardware interactive verification (VM + hosted `windows-2025` verified; physical x64 pending).
- Real frontmost macOS Safari user-session verification (owned Apple `WKWebView` WebKit engine verified; owner's live Safari profile intentionally untouched).
- Physical coexistence & clean handover with VoiceOver, NVDA, JAWS, and Orca.
- Apple Developer ID signing + notarization (macOS) and Authenticode code signing (Windows).
- Owner selection of private download hosting, invitation email approval, and `main` merge / public release authorization.
