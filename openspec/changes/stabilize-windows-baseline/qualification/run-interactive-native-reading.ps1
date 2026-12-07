# Explicit operator run only. No system configuration, installation or publication.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{40}$')][string]$ExpectedCommit,
    [Parameter(Mandatory)][ValidateSet('x64','arm64')][string]$Architecture,
    [Parameter(Mandatory)][string]$EvidenceDirectory,
    [Parameter(Mandatory)][switch]$AuthorizedInteractiveQualification
)
$ErrorActionPreference = 'Stop'
if (!$AuthorizedInteractiveQualification) { throw 'Operator authorization required' }
if (![Environment]::UserInteractive -or [Diagnostics.Process]::GetCurrentProcess().SessionId -eq 0) {
    throw 'An authorized interactive Windows session is required'
}
if ([Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString().ToLowerInvariant() -ne $Architecture -or
    [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture.ToString().ToLowerInvariant() -ne $Architecture) {
    throw 'Native operating system and PowerShell architecture must match'
}
$root = (& git rev-parse --show-toplevel).Trim()
if ($LASTEXITCODE -ne 0 -or !$root) { throw 'Run inside the exact reviewed checkout' }
Set-Location -LiteralPath $root
$actual = (& git rev-parse HEAD).Trim()
if ($LASTEXITCODE -ne 0 -or $actual -cne $ExpectedCommit) { throw 'Unexpected source revision' }
$dirty = & git status --porcelain
if ($LASTEXITCODE -ne 0 -or $dirty) { throw 'Reviewed checkout must be clean' }
$evidence = [IO.Path]::GetFullPath($EvidenceDirectory)
$rootFull = [IO.Path]::GetFullPath($root).TrimEnd('\') + '\'
if ($evidence.TrimEnd('\').StartsWith($rootFull.TrimEnd('\'),[StringComparison]::OrdinalIgnoreCase)) {
    throw 'Evidence directory must be outside the source checkout'
}
if (Test-Path -LiteralPath $evidence) { throw 'Evidence directory must be new; do not overwrite earlier results' }
[void](New-Item -ItemType Directory -Path $evidence)
$target = if ($Architecture -eq 'x64') {'x86_64-pc-windows-msvc'} else {'aarch64-pc-windows-msvc'}
$version = (Select-String -Path rust-toolchain.toml -Pattern '^channel\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
$toolchain = "$version-$target"
$manifest = [ordered]@{
    source = $actual
    architecture = $Architecture
    rust_target = $target
    os_version = [Environment]::OSVersion.Version.ToString()
    start_utc = [DateTime]::UtcNow.ToString('o')
    script_sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $PSCommandPath).Hash
    cargo_lock_sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath 'Cargo.lock').Hash
    build = 'not-run'
    source_gates = 'not-run'
    completion = 'not-run'
    interruption = 'not-run'
    acoustic = 'requires-independent-witness'
    physical_input = 'not-tested'
    coexistence = 'not-tested'
    rollback = 'not-tested'
    result = 'failed-or-blocked'
}
function Invoke-LoggedNative([string]$Name,[string[]]$Arguments,[string]$Executable) {
    $stdout = Join-Path $evidence "$Name.stdout.txt"
    $stderr = Join-Path $evidence "$Name.stderr.txt"
    $process = Start-Process -FilePath $Executable -ArgumentList $Arguments -PassThru -NoNewWindow -RedirectStandardOutput $stdout -RedirectStandardError $stderr
    try {
        if (!$process.WaitForExit(90000)) {
            $process.Kill()
            $process.WaitForExit()
            throw "$Name process deadline; forced termination is not native drain evidence"
        }
        if ($process.ExitCode -ne 0) {
            throw "$Name exit $($process.ExitCode); preserve original stdout/stderr"
        }
    } finally {
        $process.Dispose()
    }
}
try {
    # No toolchain or voice installation. Require the existing exact native compiler.
    $rustInfo = & rustc "+$toolchain" -vV
    if ($LASTEXITCODE -ne 0 -or ($rustInfo -join "\n") -notmatch "(?m)^host: $target$") {
        throw 'Required native Rust toolchain is absent or mismatched'
    }
    $rustInfo | Set-Content -LiteralPath (Join-Path $evidence 'rustc.txt')
    $env:CARGO_INCREMENTAL = '0'
    $env:CARGO_PROFILE_DEV_DEBUG = '0'
    $env:RUST_BACKTRACE = '1'
    # A fresh operator-owned build directory, outside the checkout.
    $env:CARGO_TARGET_DIR = Join-Path $evidence 'build-target'
    & cargo "+$toolchain" build --locked --target $target -p okur --bin okur --features native-preview-qualification 2>&1 |
        Tee-Object -FilePath (Join-Path $evidence 'build.txt')
    if ($LASTEXITCODE -ne 0) { $manifest.build = 'failed'; throw 'Native build failed' }
    $manifest.build = 'passed'
    $exe = Join-Path $env:CARGO_TARGET_DIR "$target\debug\okur.exe"
    $manifest.executable_sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $exe).Hash
    foreach ($gate in @('check-sources','check-crate-layers','check-structure')) {
        & (Join-Path $root ".agents\scripts\$gate.ps1") 2>&1 |
            Tee-Object -FilePath (Join-Path $evidence "$gate.txt")
        if ($LASTEXITCODE -ne 0) { $manifest.source_gates = 'failed'; throw "$gate failed" }
    }
    $manifest.source_gates = 'passed'
    $manifest.completion = 'failed-or-blocked'
    Invoke-LoggedNative 'completion' @('qualify-native-reading','--render-endpoint') $exe
    $manifest.completion = 'passed-native-protocol'
    $manifest.interruption = 'failed-or-blocked'
    Invoke-LoggedNative 'interruption' @('qualify-native-reading','--render-endpoint','--interrupt-after-start') $exe
    $manifest.interruption = 'passed-native-protocol'
    $manifest.result = 'native-protocol-only-pending-independent-review'
} finally {
    $manifest.end_utc = [DateTime]::UtcNow.ToString('o')
    $manifest | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $evidence 'run-manifest.json') -Encoding utf8
    # Record immutable receipt hashes, not private device identities or speech contents.
    Get-ChildItem -LiteralPath $evidence -File |
        Sort-Object Name | ForEach-Object {
            [pscustomobject]@{name=$_.Name; sha256=(Get-FileHash -Algorithm SHA256 -LiteralPath $_.FullName).Hash}
        } | ConvertTo-Json -Depth 3 | Set-Content -LiteralPath (Join-Path $evidence 'evidence-sha256.json') -Encoding utf8
}
