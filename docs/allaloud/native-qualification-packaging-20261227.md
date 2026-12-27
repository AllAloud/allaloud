# Native qualification packages — engineering handoff

This is packaging infrastructure for a bounded engineering test, not a release, installer or beta readiness claim. It keeps the existing runtime identities and uses the admitted AllAloud mark. Neither package is executed by its builder. Production signing, packaging, profile migration, real native first-launch/accessibility testing, rollback qualification and independent approval remain open.

## macOS Apple Silicon

Only the qualified okur-macos-ui helper is admitted, copied with its SHA-256 checked, and packaged as **AllAloud Settings Preview.app**. Its separate identity is org.allaloud.settings-preview, not a future production reader. The compiled native entry always invokes exactly the sibling helper with --settings-preview, discarding all external arguments; there is no ordinary reader binary, native acquisition or profile switch. Finder launch therefore has no permission acquisition path and uses a transient draft. The existing admitted 1024px mark is converted to a standard ICNS from 16–512pt 1x/2x assets. A native Info.plist, application name and accessible plain-text first-launch guide are included. Ad hoc signing covers the nested helper and bundle; both input and signed-helper digests are recorded. No notarization or Developer ID claim. The ZIP preserves the app via ditto, then re-extracts and verifies every file and strict deep signature.

Build only on macOS arm64 with Python 3.11+:

    cargo build --locked -p okur-macos-ui
    hash="$(shasum -a 256 target/debug/okur-macos-ui | cut -d ' ' -f 1)"
    bash tests/packaging/build-macos-settings-preview.sh target/debug/okur-macos-ui "$hash" "$RUNNER_TEMP/AllAloud-settings-preview" "$RUNNER_TEMP/AllAloud-macos-settings-preview-arm64.zip"

CI should run this after native compile/Clippy/hermetic test gates and upload only the verified ZIP as qualification-only-macos-settings-preview-arm64 keyed to the exact commit. Do not run Finder, the app, open, or the settings helper in CI. A successful native build still is not real VoiceOver/keyboard or first-launch evidence. The signed output may differ from the unsigned input, as recorded. Independently compare the input hash to the same-commit qualified binary. No binary self-certifies its source commit.

## Windows x64 / ARM64

Reuse the current same-commit native preflight binary and the existing lease-scoped PowerShell verifier; the new cross-platform Python staging command consolidates the previous inline CI packaging. It validates MZ/PE signatures, PE32+ optional header, machine, executable/DLL flag, bounded section table and raw data spans, then checks the supplied SHA-256 before and after copying. It packages the exact preflight script, notices, mark, readable instructions, source and build information; no install, ordinary start/stop shortcut or helper is added. This still contains the actual reader binary solely because the approved supervised command is inside it; ordinary activation is not authorized. It is unsigned. There is no change to the older unrelated portable release/package script, which is not suitable for this preflight.

Replace only the equivalent existing inline Windows staging step (keep actual native build and PowerShell syntax checks):

    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath target/debug/okur.exe).Hash.ToLowerInvariant()
    $architecture = if ($env:RUNNER_ARCH -eq 'ARM64') { 'arm64' } else { 'x64' }
    python tests/packaging/qualification.py windows --binary target/debug/okur.exe --sha256 $hash --architecture $architecture --stage "$env:RUNNER_TEMP/windows-preflight" --archive "$env:RUNNER_TEMP/AllAloud-windows-preflight.zip"
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Use Python 3.11+ on the runner. Preserve current qualification-only artifact naming with the platform and commit. Never launch okur.exe or the supervisor on hosted desktop. The archive's exact entries and digests are checked after compression.

## Source and notice checklist

- The committed AllAloud mark is Apache-2.0; no generated or third-party artwork introduced.
- Root LICENSE and NOTICE, retained xa11y MIT license, registry IA2 license and X.Org color-table notice from exact admitted paths are included. No corpus, private fixtures, credentials, source research or external resources copied.
- Both builders reject changed tracked inputs, existing destination/archive, input binary hash mismatch and wrong architecture; staging uses fresh directories and manifests refuse symlinks. SHA256SUMS excludes itself and records the exact sorted inventory. Verify it after extraction, against an independently trusted archive checksum. A manifest alone does not prove origin.
- Build output is scoped to caller-provided stage/archive, never an install location. Recovery instructions explicitly retain the incumbent, remove only test files after exit, and avoid security bypasses.
- The whole transitive dependency notice inventory, Apple/Windows installer identity and legal release packaging still need separate distribution review. These narrow qualification notices do not certify production licensing completeness.

## Evidence

On aiserver Debian, run PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s tests/packaging -v (5 synthetic tests: PE machine and malformed header rejection, exact manifest and tampering, symlink/existing output refusal, binary digest rejection, complete mocked Windows staging/ZIP verification). The tests never invoke binaries or touch an actual profile. bash -n tests/packaging/build-macos-settings-preview.sh also passes. Native Apple SDK, iconutil, codesign, ditto and native Windows artifacts/PowerShell verification require hosted/local qualification; no native first launch or actual accessibility, speech or reader test was run.

Existing identity task 1.3 and both closed-beta tasks 4.1 remain unchecked; this receipt is packaging preparation only.
