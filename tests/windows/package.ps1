param(
    [Parameter(Mandatory)][int]$Machine,
    [Parameter(Mandatory)][string]$Architecture
)
$ErrorActionPreference = 'Stop'
function Get-PEMachine([string]$Path) {
    $stream = [IO.File]::OpenRead((Resolve-Path $Path).Path)
    $reader = [IO.BinaryReader]::new($stream)
    try {
        if ($reader.ReadUInt16() -ne 0x5A4D) { throw "Invalid DOS signature: $Path" }
        $stream.Position = 0x3c
        $stream.Position = $reader.ReadInt32()
        if ($reader.ReadUInt32() -ne 0x4550) { throw "Invalid PE signature: $Path" }
        return $reader.ReadUInt16()
    } finally { $reader.Dispose() }
}
foreach ($name in @('AllAloud','AllAloudUI','allaloud-lab')) {
    $path = "target/release/$name.exe"
    $actual = Get-PEMachine $path
    if ($actual -ne $Machine) { throw "Wrong PE machine for ${name}: $actual, expected $Machine" }
    Write-Host "$name native $Architecture (PE machine $actual)"
}
& target/release/AllAloud.exe --help
if ($LASTEXITCODE -ne 0) { throw 'Console executable failed' }
& target/release/AllAloud.exe voices --engine no-speech
if ($LASTEXITCODE -ne 0) { throw 'Silent engine failed' }
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target/release/AllAloud.exe,target/release/AllAloudUI.exe,LICENSE,NOTICE,README.md,tests/windows/START-ALLALOUD.cmd,tests/windows/STOP-ALLALOUD.cmd,tests/windows/QUICKSTART.txt dist/
Copy-Item crates/xa11y/LICENSE dist/xa11y-LICENSE
@{ architecture=$Architecture; pe_machine=$Machine; commit=(git rev-parse HEAD); rust=(rustc "+$env:ALLALOUD_TOOLCHAIN" --version) } | ConvertTo-Json | Set-Content -Encoding utf8 dist/BUILD.json
Get-ChildItem dist -File | Get-FileHash -Algorithm SHA256 | ForEach-Object { "$($_.Hash.ToLowerInvariant())  $([IO.Path]::GetFileName($_.Path))" } | Set-Content -Encoding ascii dist/SHA256SUMS.txt
