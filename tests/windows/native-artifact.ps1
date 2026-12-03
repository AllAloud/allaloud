param([Parameter(Mandatory)][int]$Machine,
      [Parameter(Mandatory)][ValidateSet('Create','Verify','Reseal')][string]$Mode)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'build-inputs.ps1')
$inputs = Get-NativeBuildInputs
$dir = 'target/release'
$names = @('okur.exe','okur-ui.exe','okur-lab.exe')
$manifest = Join-Path $dir 'native-build.json'
$commit = (git rev-parse HEAD).Trim()
if ($LASTEXITCODE -ne 0) { throw 'Cannot identify checkout' }
$files = [ordered]@{}
foreach ($name in $names) {
    $path = Join-Path $dir $name
    $r = [IO.BinaryReader]::new([IO.File]::OpenRead((Resolve-Path $path).Path))
    try {
        if ($r.ReadUInt16() -ne 0x5a4d) { throw "Invalid DOS signature: $name" }
        $r.BaseStream.Position = 0x3c
        $r.BaseStream.Position = $r.ReadInt32()
        if ($r.ReadUInt32() -ne 0x4550 -or $r.ReadUInt16() -ne $Machine) { throw "Invalid PE architecture: $name" }
    } finally { $r.Dispose() }
    $files[$name] = (Get-FileHash $path -Algorithm SHA256).Hash.ToLowerInvariant()
}
if ($Mode -eq 'Create') {
    $rust = (& rustc "+$env:ALLALOUD_TOOLCHAIN" -vV | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) { throw 'rustc version failed' }
    @{ schema=2; commit=$commit; compiled_commit=$commit; build_inputs=$inputs; machine=$Machine; rust=$rust; runner_image=$env:ImageVersion; files=$files } |
        ConvertTo-Json -Depth 5 | Set-Content -Encoding utf8 $manifest
} else {
    $m = Get-Content -Raw $manifest | ConvertFrom-Json -AsHashtable
    if ($m.schema -ne 2 -or $m.build_inputs -cne $inputs -or $m.machine -ne $Machine -or $m.compiled_commit -notmatch '^[a-f0-9]{40}$') { throw 'Artifact input provenance mismatch' }
    foreach ($name in $names) {
        if ($m.files[$name] -cne $files[$name]) { throw "Artifact checksum mismatch: $name" }
    }
    if ($Mode -eq 'Reseal') {
        $rust = (& rustc "+$env:ALLALOUD_TOOLCHAIN" -vV | Out-String).Trim()
        if ($LASTEXITCODE -ne 0 -or $m.rust -cne $rust -or $m.runner_image -cne $env:ImageVersion) { throw 'Cached toolchain or image mismatch' }
        # Keep original compiled SHA. The artifact is now sealed for this checkout,
        # only because the exact native inputs and compiler are identical.
        $m.commit = $commit
        $m | ConvertTo-Json -Depth 5 | Set-Content -Encoding utf8 $manifest
    } elseif ($m.commit -cne $commit) { throw 'Artifact checkout mismatch' }
}
Write-Host "Verified native PE $Machine at $commit ($Mode)"
