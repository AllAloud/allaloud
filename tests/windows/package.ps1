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
foreach ($name in @('okur','okur-ui','okur-lab')) {
    $path = "target/release/$name.exe"
    $actual = Get-PEMachine $path
    if ($actual -ne $Machine) { throw "Wrong PE machine for ${name}: $actual, expected $Machine" }
    Write-Host "$name native $Architecture (PE machine $actual)"
}
& target/release/okur.exe --help
if ($LASTEXITCODE -ne 0) { throw 'Console executable failed' }
& target/release/okur.exe voices --engine no-speech
if ($LASTEXITCODE -ne 0) { throw 'Silent engine failed' }
$stage = 'dist/portable'
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item target/release/okur.exe,target/release/okur-ui.exe,LICENSE,NOTICE,README.md,tests/windows/START-ALLALOUD.cmd,tests/windows/STOP-ALLALOUD.cmd,tests/windows/START-SAFE.cmd,tests/windows/SETUP-NATURAL-VOICES.cmd,tests/windows/QUICKSTART.txt,tests/windows/ALPHA-TEST-GUIDE.txt $stage/
Copy-Item crates/xa11y/LICENSE "$stage/xa11y-LICENSE"
$native = Get-Content -Raw target/release/native-build.json | ConvertFrom-Json
@{ architecture=$Architecture; pe_machine=$Machine; commit=$native.commit; compiled_commit=$native.compiled_commit; build_inputs=$native.build_inputs; rust=$native.rust } | ConvertTo-Json | Set-Content -Encoding utf8 "$stage/BUILD.json"
Get-ChildItem $stage -File | Where-Object Name -ne SHA256SUMS.txt | Get-FileHash -Algorithm SHA256 | ForEach-Object { "$($_.Hash.ToLowerInvariant())  $([IO.Path]::GetFileName($_.Path))" } | Set-Content -Encoding ascii "$stage/SHA256SUMS.txt"

Compress-Archive -Path "$stage/*" -DestinationPath "dist/AllAloud-Windows-$Architecture.zip" -Force

$zip = "dist/AllAloud-Windows-$Architecture.zip"
(Get-FileHash $zip -Algorithm SHA256).Hash.ToLowerInvariant() + '  ' + (Split-Path $zip -Leaf) | Set-Content -Encoding ascii "$zip.sha256"
