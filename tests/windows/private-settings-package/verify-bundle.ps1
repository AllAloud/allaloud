# Verification only. Independently verify this script's SHA256 before use.
param(
 [Parameter(Mandatory=$true)][string]$Bundle,
 [Parameter(Mandatory=$true)][ValidatePattern('^[0-9a-fA-F]{40}$')][string]$ExpectedSource,
 [Parameter(Mandatory=$true)][ValidatePattern('^[0-9a-fA-F]{40}$')][string]$ExpectedImplementation,
 [Parameter(Mandatory=$true)][ValidatePattern('^[0-9a-fA-F]{40}$')][string]$ExpectedCommon,
 [Parameter(Mandatory=$true)][ValidatePattern('^[0-9a-fA-F]{64}$')][string]$ExpectedLockSha256,
 [Parameter(Mandatory=$true)][ValidatePattern('^[0-9a-fA-F]{64}$')][string]$ExpectedManifestSha256,
 [Parameter(Mandatory=$true)][ValidateSet('arm64','x64')][string]$Architecture
)
$ErrorActionPreference = 'Stop'
$root = Get-Item -LiteralPath $Bundle
if (!$root.PSIsContainer -or ($root.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Invalid bundle directory' }
$expected = @('okur.exe','okur-ui.exe','verify-bundle.ps1','settings.toml','RUNBOOK.md','approved-input.json','shared-core.txt','shared-runtime.txt','native-metadata.txt','native-owner.txt','startup.txt','settings-host.txt','build-manifest.json')
$files = @(Get-ChildItem -Force -LiteralPath $root.FullName)
if ($files.Count -ne $expected.Count -or @($files | Where-Object { $_.PSIsContainer -or ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) -or ($expected -cnotcontains $_.Name) }).Count) { throw 'Unexpected inventory' }
$manifest = Join-Path $root.FullName 'build-manifest.json'
if ((Get-FileHash -Algorithm SHA256 -LiteralPath $manifest).Hash -ne $ExpectedManifestSha256) { throw 'Manifest digest mismatch' }
$m = Get-Content -Raw -LiteralPath $manifest | ConvertFrom-Json
if ($m.source -ne $ExpectedSource -or $m.implementation -ne $ExpectedImplementation -or $m.common -ne $ExpectedCommon -or $m.cargo_lock_sha256 -ne $ExpectedLockSha256 -or $m.architecture -cne $Architecture -or $m.scope -cne 'private-settings-only-build' -or $m.application_execution -cne 'not-run' -or $m.native_endpoint -cne 'not-tested') { throw 'Wrong manifest identity or scope' }
$members = @($m.members.PSObject.Properties)
if ($members.Count -ne ($expected.Count-1)) { throw 'Wrong member count' }
foreach ($name in $expected) {
    if ($name -ceq 'build-manifest.json') { continue }
    $prop = @($members | Where-Object { $_.Name -ceq $name })
    if ($prop.Count -ne 1 -or $prop[0].Value -notmatch '^[0-9a-fA-F]{64}$') { throw "Missing digest: $name" }
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $root.FullName $name)).Hash -ne $prop[0].Value) { throw "Digest mismatch: $name" }
}
if ($m.executable_sha256 -ne $m.members.'okur.exe' -or $m.ui_executable_sha256 -ne $m.members.'okur-ui.exe' -or $m.runner_sha256 -ne $m.members.'verify-bundle.ps1') { throw 'Explicit digest fields disagree' }
foreach ($name in @('okur.exe','okur-ui.exe')) {
    $entry = @($m.imported_dlls.PSObject.Properties | Where-Object { $_.Name -ceq $name })
    if ($entry.Count -ne 1 -or !$entry[0].Value.Count) { throw 'Missing native import inventory' }
    $stream = [IO.File]::OpenRead((Join-Path $root.FullName $name))
    $reader = [IO.BinaryReader]::new($stream)
    try {
        if ($stream.Length -lt 64 -or $reader.ReadUInt16() -ne 0x5a4d) { throw 'Invalid MZ' }
        $stream.Position = 0x3c
        $offset = $reader.ReadUInt32()
        if ($offset -gt ($stream.Length-26)) { throw 'Invalid PE offset' }
        $stream.Position = $offset
        if ($reader.ReadUInt32() -ne 0x4550) { throw 'Invalid PE signature' }
        $wanted = if ($Architecture -ceq 'arm64') { 0xaa64 } else { 0x8664 }
        if ($reader.ReadUInt16() -ne $wanted) { throw 'Incorrect native machine' }
        $stream.Position = $offset+24
        if ($reader.ReadUInt16() -ne 0x20b) { throw 'Not PE32+' }
    } finally { $reader.Dispose() }
}
'Verified private build only; applications not launched.'
