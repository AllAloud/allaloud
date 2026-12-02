param([Parameter(Mandatory)][int]$Machine,
      [Parameter(Mandatory)][ValidateSet('Create','Verify')][string]$Mode)
$ErrorActionPreference = 'Stop'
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
    @{ schema=1; commit=$commit; machine=$Machine; rust=$rust; files=$files } |
        ConvertTo-Json -Depth 5 | Set-Content -Encoding utf8 $manifest
} else {
    $m = Get-Content -Raw $manifest | ConvertFrom-Json -AsHashtable
    if ($m.schema -ne 1 -or $m.commit -cne $commit -or $m.machine -ne $Machine) { throw 'Artifact provenance mismatch' }
    foreach ($name in $names) {
        if ($m.files[$name] -cne $files[$name]) { throw "Artifact checksum mismatch: $name" }
    }
}
Write-Host "Verified native PE $Machine at $commit ($Mode)"
