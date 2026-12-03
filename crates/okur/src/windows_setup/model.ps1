# Microsoft Store product: Microsoft Jenny (Natural), English (US).
# No blanket acceptance of Store agreements or bypass of package validation.
$ErrorActionPreference = 'Stop'
$winget = Get-Command winget.exe -ErrorAction SilentlyContinue
if (!$winget) { Write-Warning 'Windows Package Manager unavailable.'; exit 1 }
Write-Host 'Installing Microsoft Jenny (Natural) from Microsoft Store...'
$process = Start-Process -FilePath $winget.Source -ArgumentList @('install','--id','9PFS84F4W50P','--exact','--source','msstore','--silent','--disable-interactivity') -NoNewWindow -PassThru
if (!$process.WaitForExit(120000)) { $process.Kill(); Write-Warning 'Voice model installation timed out.'; exit 1 }
exit $process.ExitCode
