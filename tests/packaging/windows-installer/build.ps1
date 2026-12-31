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
# The upstream release page publishes this exact SHA-256:
# https://sourceforge.net/projects/nsis/files/NSIS%203/3.13/nsis-3.13.zip/download
# SourceForge can return a mirror/interstitial response instead of an archive.
# Try independent transports, never substitute a different NSIS version or
# admit a mismatched response. The last URL is a byte-identical public mirror,
# not a new trust root: every response must match the upstream pin.
$pin = 'ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8'
$uris = @(
    'https://downloads.sourceforge.net/project/nsis/NSIS%203/3.13/nsis-3.13.zip?use_mirror=pilotfiber&download=1',
    'https://downloads.sourceforge.net/project/nsis/NSIS%203/3.13/nsis-3.13.zip?use_mirror=netix&download=1',
    'https://master.dl.sourceforge.net/project/nsis/NSIS%203/3.13/nsis-3.13.zip',
    'https://github.com/egoist/mygo/releases/download/nsis-3.13/nsis-3.13.zip'
)
$accepted = $false
foreach ($uri in $uris) {
    Remove-Item -LiteralPath $nsisZip -Force -ErrorAction SilentlyContinue
    Write-Host "NSIS compiler download: $uri"
    try {
        $curlOptions = @(
            '--fail', '--silent', '--show-error', '--location',
            '--proto', '=https', '--proto-redir', '=https',
            '--connect-timeout', '10', '--max-time', '35',
            '--max-redirs', '5', '--max-filesize', '5000000',
            '--output', $nsisZip, '--write-out', 'http=%{http_code} bytes=%{size_download} type=%{content_type}', $uri
        )
        $transport = & curl.exe @curlOptions
        $transportExit = $LASTEXITCODE
        Write-Host ($transport -join ' ')
    } catch {
        Write-Warning "NSIS transport failed: $($_.Exception.Message)"
        $transportExit = -1
    }
    if ($transportExit -ne 0 -or !(Test-Path -LiteralPath $nsisZip -PathType Leaf)) {
        Write-Warning "NSIS transport did not produce an archive (exit $transportExit)"
        continue
    }
    $actual = (Get-FileHash -Algorithm SHA256 -LiteralPath $nsisZip).Hash.ToLowerInvariant()
    $length = (Get-Item -LiteralPath $nsisZip).Length
    if ($actual -eq $pin -and $length -eq 2363925) {
        Write-Host "NSIS 3.13 upstream archive verified: bytes=$length sha256=$actual"
        $accepted = $true
        break
    }
    Write-Warning "Rejected NSIS response: bytes=$length sha256=$actual; trying next pinned transport"
}
if (!$accepted) {
    Remove-Item -LiteralPath $nsisZip -Force -ErrorAction SilentlyContinue
    throw 'No NSIS 3.13 compiler transport matched the pinned upstream archive'
}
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
