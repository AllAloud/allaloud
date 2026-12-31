param([Parameter(Mandatory)][string]$Archive, [Parameter(Mandatory)][string]$Output)
$ErrorActionPreference = 'Stop'
$Native = Join-Path $Output 'native'
New-Item -ItemType Directory -Path $Native -Force | Out-Null
& "$PSScriptRoot\build-launcher.cmd" $Native
if ($LASTEXITCODE -ne 0) { throw 'Native launcher build failed' }
[xml]$mf = Get-Content -Raw -LiteralPath "$Native\embedded.manifest"
$el = $mf.SelectSingleNode("//*[local-name()='requestedExecutionLevel']")
if ($el.level -ne 'asInvoker' -or $el.uiAccess -ne 'false') { throw 'Unexpected launcher manifest' }
$nsisZip = Join-Path $Output 'nsis-3.13.zip'
$uri = 'https://downloads.sourceforge.net/project/nsis/NSIS%203/3.13/nsis-3.13.zip'
Invoke-WebRequest -Uri $uri -OutFile $nsisZip -TimeoutSec 90
$pin = 'ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8'
if ((Get-FileHash -Algorithm SHA256 $nsisZip).Hash.ToLowerInvariant() -ne $pin) { throw 'NSIS compiler archive checksum mismatch' }
Expand-Archive -LiteralPath $nsisZip -DestinationPath $Output
$nsis = Join-Path $Output 'nsis-3.13'
$notice = Join-Path $Output 'NSIS-LICENSE.txt'
# Preserve both actual upstream notices, not a copied installer implementation.
$head = [IO.File]::ReadAllBytes("$nsis\COPYING")
$tail = [IO.File]::ReadAllBytes("$nsis\Docs\Modern UI 2\License.txt")
[IO.File]::WriteAllBytes($notice, [byte[]]($head + [byte[]](13,10,13,10) + $tail))
$stage = Join-Path $Output 'payload'
python "$PSScriptRoot\stage.py" $Archive "$Native\AllAloudLauncher.exe" $notice $stage
if ($LASTEXITCODE -ne 0) { throw 'Stage verification failed' }
$compiler = Join-Path $nsis 'makensis.exe'
& $compiler /VERSION
if ($LASTEXITCODE -ne 0) { throw 'NSIS version check failed' }
foreach ($rev in @(0,1)) {
    $name = if ($rev -eq 1) { 'AllAloud-private-beta-x64-Setup.exe' } else { 'installer-revision-0-test-fixture.exe' }
    & $compiler /V3 "/DPAYLOAD=$stage" "/DOUTPUT=$Output\$name" "/DSETUP_REVISION=$rev" "$PSScriptRoot\setup.nsi"
    if ($LASTEXITCODE -ne 0 -or !(Test-Path "$Output\$name")) { throw 'Installer compilation failed' }
}
Get-FileHash -Algorithm SHA256 "$Output\AllAloud-private-beta-x64-Setup.exe", "$Native\AllAloudLauncher.exe"
