param([ValidateSet('Desktop','Chrome','Edge','Performance')][string]$Suite='Desktop')
$ErrorActionPreference = 'Stop'
$diag = (New-Item -ItemType Directory -Force "diagnostics/$Suite").FullName
$root = (Get-Location).Path
$reader = Join-Path $root 'target/release/okur.exe'
$lab = Join-Path $root 'target/release/okur-lab.exe'
$log = Join-Path $diag 'speech.jsonl'
$debug = Join-Path $diag 'reader-debug.txt'
$settings = Join-Path $env:RUNNER_TEMP ("allaloud-" + [guid]::NewGuid())
$results = [Collections.Generic.List[object]]::new()
$readerProcess = $null
$fixtureProcess = $null
$browserProcess = $null
$failed = $false
$phase = 'runner-session'
function Record([string]$Name,[string]$Status,[string]$Detail,[hashtable]$Metrics=@{}) {
    $results.Add(@{name=$Name;status=$Status;detail=$Detail;metrics=$Metrics})
    Write-Host "[$Status] $Name - $Detail"
}
function Invoke-Lab {
    & $lab @args 2>&1 | Tee-Object -FilePath (Join-Path $diag 'lab-commands.txt') -Append | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "Lab failed: $args" }
}
function Read-Speech {
    if (Test-Path $log) {
        foreach ($line in Get-Content $log) {
            try { $entry = ConvertFrom-Json $line -ErrorAction Stop; if ($entry.kind -eq 'speak') { $entry } } catch {}
        }
    }
}
function Wait-Condition([scriptblock]$Condition,[string]$Description,[int]$Seconds=15) {
    $end = [DateTime]::UtcNow.AddSeconds($Seconds)
    do { if (& $Condition) { return }; Start-Sleep -Milliseconds 100 } while ([DateTime]::UtcNow -lt $end)
    throw "Timed out: $Description"
}
function Assert-Announcement([string]$Name,[string]$Pattern,[scriptblock]$Action) {
    $script:phase = $Name
    $before = @(Read-Speech).Count
    $start = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    & $Action
    Wait-Condition { ((@(Read-Speech) | Select-Object -Skip $before | ForEach-Object text) -join ' ') -match $Pattern } $Name
    $fresh = @(Read-Speech | Select-Object -Skip $before)
    $matching = @($fresh | Where-Object { $_.text -match $Pattern })
    $latency = if ($matching.Count -gt 0) { [long]$matching[0].t_ms - $start } else { $null }
    $readerProcess.Refresh()
    Record $Name 'passed' (($fresh | ForEach-Object text) -join ' | ') @{
        command_to_speech_log_ms=$latency; matching_entries=$matching.Count
        speech_entries=$fresh.Count; working_set_bytes=$readerProcess.WorkingSet64
        cpu_seconds=$readerProcess.TotalProcessorTime.TotalSeconds
    }
}
function Wait-Front([string]$Title) {
    Wait-Condition {
        if ($fixtureProcess) {
            $fixtureProcess.Refresh()
            if ($fixtureProcess.HasExited) { throw "Fixture exited: $($fixtureProcess.ExitCode)" }
        }
        $out = & $lab front $Title 2>&1
        $code = $LASTEXITCODE
        $out | Out-File (Join-Path $diag 'window-lookup.txt') -Append
        $code -eq 0
    } "foreground window $Title" 40
}
function Stop-Reader {
    if (!$readerProcess) { Record 'graceful-stop' 'blocked' 'Reader was not started'; return }
    $readerProcess.Refresh()
    if ($readerProcess.HasExited) { throw "Reader exited unexpectedly: $($readerProcess.ExitCode)" }
    & $reader quit
    if ($LASTEXITCODE -ne 0) { throw 'Reader quit command failed' }
    Wait-Condition { $readerProcess.Refresh(); $readerProcess.HasExited } 'reader graceful stop'
    if ($readerProcess.ExitCode -ne 0) { throw "Reader exited with $($readerProcess.ExitCode)" }
    Record 'graceful-stop' 'passed' 'Reader exited'
}
try {
    $session = (Get-Process -Id $PID).SessionId
    Record 'runner-session' 'info' "Session=$session UserInteractive=$([Environment]::UserInteractive) Architecture=$env:PROCESSOR_ARCHITECTURE Image=$env:ImageVersion"
    if ($session -eq 0 -or ![Environment]::UserInteractive) { throw 'Runner lacks an interactive Windows session' }
    New-Item -ItemType Directory -Force $settings | Out-Null
    $phase = 'reader-startup'
    $start = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    $readerProcess = Start-Process $reader -ArgumentList @('run','--engine','no-speech','--keyboard-layout','desktop','--settings',('"' + $settings + '"'),'--speech-log',('"' + $log + '"'),'--debug-log',('"' + $debug + '"')) -PassThru -RedirectStandardOutput (Join-Path $diag 'reader-stdout.txt') -RedirectStandardError (Join-Path $diag 'reader-stderr.txt')
    Wait-Condition {
        $readerProcess.Refresh()
        if ($readerProcess.HasExited) { throw "Reader exited: $($readerProcess.ExitCode)" }
        (Test-Path $debug) -and ((Get-Content -Raw $debug) -match 'keyboard hook installed successfully')
    } 'reader keyboard hook initialization'
    Record 'reader-startup' 'passed' 'Keyboard hook installed; not audible readiness' @{launch_to_hook_observed_ms=([DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()-$start)}
    if ($Suite -in @('Desktop','Performance')) {
        $phase = 'fixture-startup'
        $fixturePath = Join-Path $root 'tests/windows/desktop-fixture.ps1'
        # Use the same native PowerShell as the runner; log architecture and window lifecycle.
        $shell = Join-Path $PSHOME 'pwsh.exe'
        $fixtureProcess = Start-Process $shell -ArgumentList @('-NoProfile','-STA','-ExecutionPolicy','Bypass','-File',('"' + $fixturePath + '"')) -PassThru -RedirectStandardOutput (Join-Path $diag 'fixture-stdout.txt') -RedirectStandardError (Join-Path $diag 'fixture-stderr.txt')
        Wait-Front 'AllAloud CI Window'
        Record 'fixture-startup' 'passed' "PID=$($fixtureProcess.Id) Session=$($fixtureProcess.SessionId)"
        Start-Sleep -Seconds 1
        Assert-Announcement 'window-title-hotkey' 'AllAloud\s+CI\s+Window' { Invoke-Lab keys --allow pwsh --title 'AllAloud CI Window' 'Insert+T' }
        Assert-Announcement 'focused-button' 'Alpha\s+action' { Invoke-Lab keys --allow pwsh --title 'AllAloud CI Window' 'Insert+Tab' }
        Assert-Announcement 'tab-navigation' 'Beta\s+action' { Invoke-Lab keys --allow pwsh --title 'AllAloud CI Window' 'Tab' }
        Assert-Announcement 'native-dialog' 'Gamma\s+dialog' { Invoke-Lab keys --allow pwsh --title 'AllAloud CI Window' 'Enter' }
        Invoke-Lab keys --allow pwsh --title 'Gamma dialog' 'Escape'
        Invoke-Lab front 'AllAloud CI Window'
        Assert-Announcement 'edit-focus' 'Delta\s+editor|Delta\s+text' { Invoke-Lab keys --allow pwsh --title 'AllAloud CI Window' 'Tab' }
        if ($Suite -eq 'Desktop') {
            Assert-Announcement 'checkbox-focus' 'Epsilon\s+checkbox' { Invoke-Lab keys --allow pwsh --title 'AllAloud CI Window' 'Tab' }
            Assert-Announcement 'checkbox-state' '(?<!un)\bchecked\b' { Invoke-Lab keys --allow pwsh --title 'AllAloud CI Window' 'Space' }
            Assert-Announcement 'radio-focus' 'Zeta\s+radio' { Invoke-Lab keys --allow pwsh --title 'AllAloud CI Window' 'Tab' }
            Assert-Announcement 'slider-focus' 'Eta\s+slider' { Invoke-Lab keys --allow pwsh --title 'AllAloud CI Window' 'Tab' }
            Assert-Announcement 'multiline-focus' 'Theta\s+document' { Invoke-Lab keys --allow pwsh --title 'AllAloud CI Window' 'Tab' }
        } else {
            Invoke-Lab keys --allow pwsh --title 'AllAloud CI Window' 'Shift+Tab' 'Shift+Tab'
            for ($i=0; $i -lt 30; $i++) {
                $key = if ($i % 2 -eq 0) { 'Tab' } else { 'Shift+Tab' }
                $pattern = if ($i % 2 -eq 0) { 'Beta\s+action' } else { 'Alpha\s+action' }
                Assert-Announcement ("focus-sample-{0:D3}" -f $i) $pattern { Invoke-Lab keys --allow pwsh --title 'AllAloud CI Window' $key }
            }
        }
    } else {
        $phase = 'browser-startup'
        $chrome = @("$env:ProgramFiles\Google\Chrome\Application\chrome.exe","${env:ProgramFiles(x86)}\Google\Chrome\Application\chrome.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
        $edge = @("$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe","${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
        $browser = if ($Suite -eq 'Chrome') { $chrome } else { $edge }
        if (!$browser) { throw "Required browser $Suite not installed" }
        $html = Join-Path $diag 'web-fixture.html'
        '<!doctype html><html lang="en"><title>AllAloud Web CI</title><h1>Orchard heading</h1><p>Test page</p><a href="#end">Silver link</a><h2 id="end">Meadow heading</h2><button>Amber button</button><main aria-label="Cedar landmark"><table><caption>Quartz table</caption><tr><th>Fruit</th><th>Count</th></tr><tr><td>Pear</td><td>3</td></tr></table><ul><li>Juniper item</li><li>Maple item</li></ul><label>Indigo field<input type="text"></label><label><input type="checkbox">Ruby checkbox</label></main></html>' | Set-Content -Encoding utf8 $html
        $profile = Join-Path $settings 'browser-profile'
        $browserProcess = Start-Process $browser -ArgumentList @('--no-first-run','--no-default-browser-check','--disable-background-networking','--force-renderer-accessibility',('--user-data-dir="' + $profile + '"'),('"' + ([uri]$html).AbsoluteUri + '"')) -PassThru
        $browserName = [IO.Path]::GetFileNameWithoutExtension($browser)
        Record 'browser-version' 'info' (Get-Item $browser).VersionInfo.FileVersion
        Wait-Front 'AllAloud Web CI'
        Start-Sleep -Seconds 3
        foreach ($case in @(
            @('web-heading-navigation','Orchard\s+heading|Meadow\s+heading','h'),
            @('web-link-navigation','Silver\s+link','u'),
            @('web-button-navigation','Amber\s+button','b'),
            @('web-table-navigation','Quartz\s+table|Fruit','t'),
            @('web-list-navigation','Juniper\s+item|list of 2|list.*2 items','l'),
            @('web-form-navigation','Indigo\s+field','e'),
            @('web-checkbox-navigation','Ruby\s+checkbox','x'),
            @('web-landmark-navigation','Cedar\s+landmark','r')
        )) {
            $phase = $case[0]
            try {
                Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'Ctrl+Home'
                Assert-Announcement $case[0] $case[1] { Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' $case[2] }
            } catch {
                Record $case[0] 'failed' $_.Exception.Message
                $failed = $true
            }
        }
    }
} catch {
    Record $phase 'failed' $_.Exception.Message
    $failed = $true
} finally {
    try { Stop-Reader } catch { Record 'graceful-stop' 'failed' $_.Exception.Message; $failed = $true }
    try {
        if ($fixtureProcess) {
            $fixtureProcess.Refresh()
            @{pid=$fixtureProcess.Id; exited=$fixtureProcess.HasExited; handle=[long]$fixtureProcess.MainWindowHandle; title=$fixtureProcess.MainWindowTitle} |
                ConvertTo-Json | Set-Content (Join-Path $diag 'fixture-process.json')
        }
    } catch { Record 'fixture-diagnostics' 'failed' $_.Exception.Message; $failed = $true }
    foreach ($p in @($readerProcess,$fixtureProcess,$browserProcess)) {
        if ($p) { $p.Refresh(); if (!$p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } }
    }
    $expected = @('reader-startup','graceful-stop')
    if ($Suite -in @('Desktop','Performance')) {
        $expected += @('fixture-startup','window-title-hotkey','focused-button','tab-navigation','native-dialog','edit-focus')
        if ($Suite -eq 'Desktop') { $expected += @('checkbox-focus','checkbox-state','radio-focus','slider-focus','multiline-focus') }
        else { $expected += @(0..29 | ForEach-Object { "focus-sample-{0:D3}" -f $_ }) }
    } else {
        $expected += @('web-heading-navigation','web-link-navigation','web-button-navigation','web-table-navigation','web-list-navigation','web-form-navigation','web-checkbox-navigation','web-landmark-navigation')
    }
    foreach ($name in $expected) {
        if ($name -notin @($results | ForEach-Object { $_.name })) { Record $name 'not-reached' 'Prerequisite or earlier dependent step failed'; $failed = $true }
    }
    ConvertTo-Json -InputObject @($results.ToArray()) -Depth 6 | Set-Content -Encoding utf8 (Join-Path $diag 'live-results.json')
}
if ($failed) { throw "$Suite validation failed; see $diag" }
