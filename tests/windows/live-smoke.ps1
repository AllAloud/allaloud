$ErrorActionPreference = 'Stop'
$diag = (New-Item -ItemType Directory -Force diagnostics).FullName
$root = (Get-Location).Path
$reader = Join-Path $root 'target/release/AllAloud.exe'
$lab = Join-Path $root 'target/release/allaloud-lab.exe'
$log = Join-Path $diag 'speech.jsonl'
$debug = Join-Path $diag 'reader-debug.txt'
$settings = Join-Path $env:RUNNER_TEMP ("allaloud-" + [guid]::NewGuid())
$results = [Collections.Generic.List[object]]::new()
$readerProcess = $null
$fixtureProcess = $null
$browserProcess = $null
function Record([string]$Name,[string]$Status,[string]$Detail) {
    $results.Add(@{name=$Name;status=$Status;detail=$Detail})
    Write-Host "[$Status] $Name - $Detail"
}
function Invoke-Lab {
    & $lab @args
    if ($LASTEXITCODE -ne 0) { throw "Lab failed: $args" }
}
function Read-Speech {
    if (Test-Path $log) {
        foreach ($line in Get-Content $log) {
            try { $entry = ConvertFrom-Json $line -ErrorAction Stop; if ($entry.kind -eq 'speak') { [string]$entry.text } } catch {}
        }
    }
}
function Wait-Condition([scriptblock]$Condition,[string]$Description,[int]$Seconds=15) {
    $end = [DateTime]::UtcNow.AddSeconds($Seconds)
    do { if (& $Condition) { return }; Start-Sleep -Milliseconds 250 } while ([DateTime]::UtcNow -lt $end)
    throw "Timed out: $Description"
}
function Assert-Announcement([string]$Name,[string]$Pattern,[scriptblock]$Action) {
    $before = @(Read-Speech).Count
    & $Action
    Wait-Condition { ((@(Read-Speech) | Select-Object -Skip $before) -join ' ') -match $Pattern } $Name
    Record $Name 'passed' ((@(Read-Speech) | Select-Object -Skip $before) -join ' | ')
}
try {
    $session = (Get-Process -Id $PID).SessionId
    Record 'runner-session' 'info' "Session=$session UserInteractive=$([Environment]::UserInteractive) Architecture=$env:PROCESSOR_ARCHITECTURE"
    if ($session -eq 0 -or ![Environment]::UserInteractive) { throw 'Runner lacks an interactive Windows session' }
    if (!(Test-Path $reader) -or !(Test-Path $lab)) { throw 'Missing build artifacts' }
    New-Item -ItemType Directory -Force $settings | Out-Null
    $readerProcess = Start-Process $reader -ArgumentList @('run','--engine','no-speech','--keyboard-layout','desktop','--settings',('"' + $settings + '"'),'--speech-log',('"' + $log + '"'),'--debug-log',('"' + $debug + '"')) -PassThru -RedirectStandardOutput (Join-Path $diag 'reader-stdout.txt') -RedirectStandardError (Join-Path $diag 'reader-stderr.txt')
    Wait-Condition { !$readerProcess.HasExited -and (Test-Path $log) } 'reader initialization'
    $fixturePath = Join-Path $root 'tests/windows/desktop-fixture.ps1'
    $fixtureProcess = Start-Process powershell.exe -ArgumentList @('-NoProfile','-STA','-ExecutionPolicy','Bypass','-File',('"' + $fixturePath + '"')) -PassThru -RedirectStandardOutput (Join-Path $diag 'fixture-stdout.txt') -RedirectStandardError (Join-Path $diag 'fixture-stderr.txt')
    # A nonzero MainWindowHandle does not establish that the expected window is visible.
    # Wait for the same foreground lookup the next interaction depends on.
    Wait-Condition {
        $fixtureProcess.Refresh()
        if ($fixtureProcess.HasExited) { throw "WinForms fixture exited: $($fixtureProcess.ExitCode)" }
        & $lab front 'AllAloud CI Window' 2>$null | Out-Null
        $LASTEXITCODE -eq 0
    } 'visible WinForms fixture window' 25
    Start-Sleep -Seconds 1
    Assert-Announcement 'window-title-hotkey' 'AllAloud\s+CI\s+Window' { Invoke-Lab keys --allow powershell --title 'AllAloud CI Window' 'Insert+T' }
    Assert-Announcement 'focused-button' 'Alpha\s+action' { Invoke-Lab keys --allow powershell --title 'AllAloud CI Window' 'Insert+Tab' }
    Assert-Announcement 'tab-navigation' 'Beta\s+action' { Invoke-Lab keys --allow powershell --title 'AllAloud CI Window' 'Tab' }
    Assert-Announcement 'native-dialog' 'Gamma\s+dialog' { Invoke-Lab keys --allow powershell --title 'AllAloud CI Window' 'Enter' }
    Invoke-Lab keys --allow powershell --title 'Gamma dialog' 'Escape'
    Invoke-Lab front 'AllAloud CI Window'
    Assert-Announcement 'edit-focus' 'Delta\s+editor|Delta\s+text' { Invoke-Lab keys --allow powershell --title 'AllAloud CI Window' 'Tab' }
    # Use a local synthetic web page, with no external network or personal data.
    $chrome = @("$env:ProgramFiles\Google\Chrome\Application\chrome.exe","${env:ProgramFiles(x86)}\Google\Chrome\Application\chrome.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
    $edge = @("$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe","${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
    $browser = if ($chrome) { $chrome } else { $edge }
    if ($browser) {
        $html = Join-Path $diag 'web-fixture.html'
        '<!doctype html><html lang="en"><title>AllAloud Web CI</title><h1>Orchard heading</h1><p>Test page</p><a href="#end">Silver link</a><h2 id="end">Meadow heading</h2><button>Amber button</button></html>' | Set-Content -Encoding utf8 $html
        $profile = Join-Path $settings 'browser-profile'
        $browserProcess = Start-Process $browser -ArgumentList @('--no-first-run','--no-default-browser-check','--disable-background-networking','--force-renderer-accessibility',('--user-data-dir="' + $profile + '"'),('"' + ([uri]$html).AbsoluteUri + '"')) -PassThru
        $browserName = [IO.Path]::GetFileNameWithoutExtension($browser)
        Wait-Condition { & $lab front 'AllAloud Web CI' 2>$null | Out-Null; $LASTEXITCODE -eq 0 } 'browser window' 25
        Start-Sleep -Seconds 3
        Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'Ctrl+Home'
        Assert-Announcement 'web-heading-navigation' 'Orchard\s+heading|Meadow\s+heading' { Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'h' }
        Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'Ctrl+Home'
        # JAWS-style K navigates PlaceMarkers; U navigates unvisited links.
        Assert-Announcement 'web-link-navigation' 'Silver\s+link' { Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'u' }
    } else { Record 'browser' 'blocked' 'Chrome and Edge not installed'; throw 'No browser for web checks' }
    & $reader quit
    if ($LASTEXITCODE -ne 0) { throw 'Reader quit command failed' }
    Wait-Condition { $readerProcess.Refresh(); $readerProcess.HasExited } 'reader graceful stop'
    if ($readerProcess.ExitCode -ne 0) { throw "Reader exited with $($readerProcess.ExitCode)" }
    Record 'graceful-stop' 'passed' 'Reader exited'
} catch {
    Record 'live-smoke' 'failed' $_.Exception.Message
    throw
} finally {
    foreach ($p in @($readerProcess,$fixtureProcess,$browserProcess)) {
        if ($p) { $p.Refresh(); if (!$p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } }
    }
    $results | ConvertTo-Json -Depth 4 | Set-Content -Encoding utf8 (Join-Path $diag 'live-results.json')
}
