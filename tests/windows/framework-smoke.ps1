param([Parameter(Mandatory)][ValidateSet('Electron','Tauri')][string]$Framework,
      [Parameter(Mandatory)][int]$Machine)
$ErrorActionPreference='Stop'
$diag=(New-Item -ItemType Directory -Force "diagnostics/$Framework-build").FullName
$root=(Get-Location).Path
$fixtureDir=Join-Path $root "tests/windows/$($Framework.ToLowerInvariant())-fixture"
if ($Framework -eq 'Electron') {
    Push-Location $fixtureDir
    try {
        npm ci --no-audit --no-fund
        if ($LASTEXITCODE -ne 0) { throw 'Electron fixture dependency installation failed' }
        $exe=Join-Path $fixtureDir 'node_modules/electron/dist/electron.exe'
    } finally { Pop-Location }
} else {
    $version=(Select-String -Path rust-toolchain.toml -Pattern '^channel\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
    $target=if ($Machine -eq 43620) { 'aarch64-pc-windows-msvc' } else { 'x86_64-pc-windows-msvc' }
    $toolchain="$version-$target"
    rustup toolchain install $toolchain --profile minimal
    if ($LASTEXITCODE -ne 0) { throw 'Native fixture Rust install failed' }
    $env:CARGO_TARGET_DIR=Join-Path $env:RUNNER_TEMP 'allaloud-tauri-target'
    cargo "+$toolchain" build --release --locked --manifest-path (Join-Path $fixtureDir 'Cargo.toml')
    if ($LASTEXITCODE -ne 0) { throw 'Native Tauri fixture build failed' }
    $exe=Join-Path $env:CARGO_TARGET_DIR 'release/allaloud-tauri-fixture.exe'
}
# Verify actual machine, not just target selection or emulator behavior.
$r=[IO.BinaryReader]::new([IO.File]::OpenRead($exe))
try {
    if ($r.ReadUInt16() -ne 0x5a4d) { throw 'Invalid fixture DOS signature' }
    $r.BaseStream.Position=0x3c
    $r.BaseStream.Position=$r.ReadInt32()
    if ($r.ReadUInt32() -ne 0x4550 -or $r.ReadUInt16() -ne $Machine) { throw 'Wrong framework fixture PE architecture' }
} finally { $r.Dispose() }
@{framework=$Framework;machine=$Machine;exe=(Split-Path $exe -Leaf);sha256=(Get-FileHash $exe -Algorithm SHA256).Hash;status='passed'} |
    ConvertTo-Json | Set-Content -Encoding utf8 (Join-Path $diag 'build-results.json')
& "$PSScriptRoot/live-smoke.ps1" -Suite $Framework -FixtureExecutable $exe
