# Hosted disposable terminal only. Synthetic input, no shell evaluation.
param([Parameter(Mandatory)][string]$Journal)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'fixture-journal.ps1')
$Host.UI.RawUI.WindowTitle='AllAloud Synthetic Console CI'
Write-FixtureEvent 'ready' 'console'
[Console]::WriteLine('Synthetic terminal ready')
# Fixed bounded count; parent owns deadline and process termination.
for ($i=1;$i -le 2;$i++) {
    $line=[Console]::ReadLine()
    if ($null -eq $line) {break}
    Write-FixtureEvent 'input-match' 'console' "$($i):$($line -ceq 'abc')"
    [Console]::WriteLine('Synthetic console update')
    Write-FixtureEvent 'independent-output' 'console' ([string]$i)
}
# Distinct application emissions; no dynamic command evaluation.
for ($i=1; $i -le 32; $i++) {
    [Console]::WriteLine(('Synthetic burst {0:D2}' -f $i))
    Write-FixtureEvent 'burst-output' 'console' ([string]$i)
}
[Console]::WriteLine('Synthetic final prompt>')
Write-FixtureEvent 'prompt-output' 'console' 'Synthetic final prompt>'
# Keep the fixture alive until the harness has observed the second result.
Start-Sleep -Seconds 5
