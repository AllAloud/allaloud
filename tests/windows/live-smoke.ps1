param([ValidateSet('Desktop','Chrome','Edge','Performance','Advanced','Recovery','Notepad','Explorer','ChromeModes','EdgeModes','LargeDocument','Storm')][string]$Suite='Desktop')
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
$applicationProcess = $null
$failed = $false
$phase = 'runner-session'
$fixtureShell = Join-Path $PSHOME 'pwsh.exe'
. (Join-Path $PSScriptRoot 'runner-preflight.ps1')
$fixtureApp = [IO.Path]::GetFileNameWithoutExtension($fixtureShell)
$clock = [Diagnostics.Stopwatch]::StartNew()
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
        cpu_seconds=$readerProcess.TotalProcessorTime.TotalSeconds; elapsed_ms=$clock.Elapsed.TotalMilliseconds
    }
}
function Wait-Front([string]$Title) {
    Wait-Condition {
        if ($fixtureProcess) {
            $fixtureProcess.Refresh()
            if ($fixtureProcess.HasExited) { throw "Fixture exited: $($fixtureProcess.ExitCode)" }
        }
        Invoke-LabDesktopPreflight (Join-Path $diag 'foreground.jsonl')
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
    Invoke-LabDesktopPreflight (Join-Path $diag 'foreground.jsonl')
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
    if ($Suite -in @('Desktop','Performance','Storm')) {
        $phase = 'fixture-startup'
        $fixturePath = Join-Path $root 'tests/windows/desktop-fixture.ps1'
        # Use the same native PowerShell as the runner; log architecture and window lifecycle.
        $shell = $fixtureShell
        $fixtureProcess = Start-Process $shell -ArgumentList @('-NoProfile','-STA','-ExecutionPolicy','Bypass','-File',('"' + $fixturePath + '"')) -PassThru -RedirectStandardOutput (Join-Path $diag 'fixture-stdout.txt') -RedirectStandardError (Join-Path $diag 'fixture-stderr.txt')
        Wait-Front 'AllAloud CI Window'
        Record 'fixture-startup' 'passed' "PID=$($fixtureProcess.Id) Session=$($fixtureProcess.SessionId)"
        Start-Sleep -Seconds 1
        if ($Suite -eq 'Storm') {
            Assert-Announcement 'storm-initial-focus' 'Alpha\s+action' { Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' 'Insert+Tab' }
            $phase = 'storm-input'
            $before = @(Read-Speech).Count
            $start = $clock.Elapsed.TotalMilliseconds
            $keys = @(1..100 | ForEach-Object { 'Tab'; 'Shift+Tab' })
            Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' @keys
            Start-Sleep -Seconds 2
            $fresh = @(Read-Speech | Select-Object -Skip $before)
            $actual = @($fresh | Where-Object { $_.text -match 'Alpha\s+action|Beta\s+action' })
            $readerProcess.Refresh()
            Record 'storm-input' 'passed' '200 guarded key chords delivered; speech count is observational, not a required one-to-one mapping' @{
                intended_keys=200; observed_matching_speech_entries=$actual.Count; elapsed_ms=($clock.Elapsed.TotalMilliseconds-$start)
                working_set_bytes=$readerProcess.WorkingSet64; cpu_seconds=$readerProcess.TotalProcessorTime.TotalSeconds
            }
            Assert-Announcement 'storm-recovery-focus' 'Alpha\s+action' { Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' 'Insert+Tab' }
            Assert-Announcement 'storm-recovery-navigation' 'Beta\s+action' { Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' 'Tab' }
        } else {
        Assert-Announcement 'window-title-hotkey' 'AllAloud\s+CI\s+Window' { Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' 'Insert+T' }
        Assert-Announcement 'focused-button' 'Alpha\s+action' { Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' 'Insert+Tab' }
        Assert-Announcement 'tab-navigation' 'Beta\s+action' { Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' 'Tab' }
        Assert-Announcement 'native-dialog' 'Gamma\s+dialog' { Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' 'Enter' }
        Invoke-Lab keys --allow $fixtureApp --title 'Gamma dialog' 'Escape'
        Invoke-Lab front 'AllAloud CI Window'
        Assert-Announcement 'edit-focus' 'Delta\s+editor|Delta\s+text' { Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' 'Tab' }
        if ($Suite -eq 'Desktop') {
            Assert-Announcement 'checkbox-focus' 'Epsilon\s+checkbox' { Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' 'Tab' }
            Assert-Announcement 'checkbox-state' '(?<!not )(?<!un)\bchecked\b' { Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' 'Space' }
            Assert-Announcement 'radio-focus' 'Zeta\s+radio' { Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' 'Tab' }
            Assert-Announcement 'radio-selection' 'Zeta\s+alternate' { Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' 'Right' }
            Assert-Announcement 'slider-focus' 'Eta\s+slider' { Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' 'Tab' }
            Assert-Announcement 'multiline-focus' 'Theta\s+document' { Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' 'Tab' }
        } else {
            Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' 'Shift+Tab' 'Shift+Tab'
            for ($i=0; $i -lt 30; $i++) {
                $key = if ($i % 2 -eq 0) { 'Tab' } else { 'Shift+Tab' }
                $pattern = if ($i % 2 -eq 0) { 'Beta\s+action' } else { 'Alpha\s+action' }
                Assert-Announcement ("focus-sample-{0:D3}" -f $i) $pattern { Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' $key }
            }
        }
        }
    } elseif ($Suite -in @('Advanced','Recovery')) {
        $phase = 'fixture-startup'
        $fixtureName = if ($Suite -eq 'Advanced') { 'advanced-fixture.ps1' } else { 'desktop-fixture.ps1' }
        $title = if ($Suite -eq 'Advanced') { 'AllAloud Advanced CI' } else { 'AllAloud CI Window' }
        $fixturePath = Join-Path $root "tests/windows/$fixtureName"
        $shell = $fixtureShell
        $fixtureProcess = Start-Process $shell -ArgumentList @('-NoProfile','-STA','-ExecutionPolicy','Bypass','-File',('"' + $fixturePath + '"')) -PassThru -RedirectStandardOutput (Join-Path $diag 'fixture-stdout.txt') -RedirectStandardError (Join-Path $diag 'fixture-stderr.txt')
        Wait-Front $title
        Record 'fixture-startup' 'passed' "PID=$($fixtureProcess.Id)"
        Start-Sleep -Seconds 1
        if ($Suite -eq 'Advanced') {
            Assert-Announcement 'native-text-focus' 'Sapphire\s+editor|Xq\s+Bravo\s+Cedar' { Invoke-Lab keys --allow $fixtureApp --title $title 'Insert+Tab' }
            Invoke-Lab keys --allow $fixtureApp --title $title 'Home'
            Assert-Announcement 'native-character' '\bq\b' { Invoke-Lab keys --allow $fixtureApp --title $title 'Right' }
            Assert-Announcement 'native-word' '\bBravo\b' { Invoke-Lab keys --allow $fixtureApp --title $title 'Ctrl+Right' }
            Invoke-Lab keys --allow $fixtureApp --title $title 'Ctrl+Shift+Right'
            Assert-Announcement 'native-selection' '\bBravo\b' { Invoke-Lab keys --allow $fixtureApp --title $title 'Insert+Shift+Down' }
            Assert-Announcement 'native-multiline-focus' 'Lapis\s+multiline|First synthetic sentence' { Invoke-Lab keys --allow $fixtureApp --title $title 'Tab' }
            Invoke-Lab keys --allow $fixtureApp --title $title 'Ctrl+Home'
            Assert-Announcement 'native-line' 'Second synthetic sentence' { Invoke-Lab keys --allow $fixtureApp --title $title 'Down' }
            Assert-Announcement 'native-list-focus' 'Planet\s+list|Mercury\s+item' { Invoke-Lab keys --allow $fixtureApp --title $title 'Tab' }
            Assert-Announcement 'native-list-next' 'Venus\s+item' { Invoke-Lab keys --allow $fixtureApp --title $title 'Down' }
            Assert-Announcement 'native-tree-focus' 'Planet\s+tree|Saturn\s+root' { Invoke-Lab keys --allow $fixtureApp --title $title 'Tab' }
            Invoke-Lab keys --allow $fixtureApp --title $title 'Right'
            Assert-Announcement 'native-tree-child' 'Titan\s+child' { Invoke-Lab keys --allow $fixtureApp --title $title 'Down' }
            Assert-Announcement 'native-grid-focus' 'Planet\s+grid|Neptune' { Invoke-Lab keys --allow $fixtureApp --title $title 'Tab' }
            Assert-Announcement 'native-menu' 'Open\s+synthetic' { Invoke-Lab keys --allow $fixtureApp --title $title 'Alt+F' }
            Assert-Announcement 'native-menu-nested' 'Nested' { Invoke-Lab keys --allow $fixtureApp --title $title 'Down' }
            Assert-Announcement 'native-menu-leaf' 'Leaf\s+command' { Invoke-Lab keys --allow $fixtureApp --title $title 'Right' }
        } else {
            Assert-Announcement 'recovery-initial-focus' 'Alpha\s+action' { Invoke-Lab keys --allow $fixtureApp --title $title 'Insert+Tab' }
            $phase = 'fixture-close'
            Invoke-Lab keys --allow $fixtureApp --title $title 'Alt+F4'
            Wait-Condition { $fixtureProcess.Refresh(); $fixtureProcess.HasExited } 'fixture process closed'
            Record 'fixture-close' 'passed' 'Synthetic application closed without stopping reader'
            $phase = 'fixture-restart'
            $fixtureProcess = Start-Process $shell -ArgumentList @('-NoProfile','-STA','-ExecutionPolicy','Bypass','-File',('"' + $fixturePath + '"')) -PassThru -RedirectStandardOutput (Join-Path $diag 'fixture-restart-stdout.txt') -RedirectStandardError (Join-Path $diag 'fixture-restart-stderr.txt')
            Wait-Front $title
            Record 'fixture-restart' 'passed' "PID=$($fixtureProcess.Id)"
            Assert-Announcement 'recovery-focus' 'Alpha\s+action' { Invoke-Lab keys --allow $fixtureApp --title $title 'Insert+Tab' }
            Assert-Announcement 'recovery-navigation' 'Beta\s+action' { Invoke-Lab keys --allow $fixtureApp --title $title 'Tab' }
        }
    } elseif ($Suite -in @('Notepad','Explorer')) {
        $phase = 'application-startup'
        $testFolder = Join-Path $settings 'AllAloudSyntheticFolder'
        New-Item -ItemType Directory -Force $testFolder | Out-Null
        $file = Join-Path $testFolder 'AllAloudSyntheticDocument.txt'
        "First synthetic sentence.$([Environment]::NewLine)Second synthetic sentence." | Set-Content -Encoding utf8 $file
        if ($Suite -eq 'Notepad') {
            $app = Get-Command notepad.exe -ErrorAction SilentlyContinue
            if (!$app) { throw 'Notepad executable not available' }
            $applicationProcess = Start-Process $app.Source -ArgumentList ('"' + $file + '"') -PassThru
            $title = 'AllAloudSyntheticDocument'
            $appName = 'notepad'
        } else {
            $app = Get-Command explorer.exe -ErrorAction SilentlyContinue
            if (!$app) { throw 'Explorer executable not available' }
            $applicationProcess = Start-Process $app.Source -ArgumentList ('/select,"' + $file + '"') -PassThru
            $title = 'AllAloudSyntheticFolder'
            $appName = 'explorer'
        }
        Wait-Front $title
        Record 'application-startup' 'passed' $title
        Start-Sleep -Seconds 1
        Assert-Announcement 'application-title' $title { Invoke-Lab keys --allow $appName --title $title 'Insert+T' }
        if ($Suite -eq 'Notepad') {
            Invoke-Lab keys --allow $appName --title $title 'Ctrl+Home'
            Assert-Announcement 'notepad-line' 'Second synthetic sentence' { Invoke-Lab keys --allow $appName --title $title 'Down' }
        } else {
            Assert-Announcement 'explorer-selection' 'AllAloudSyntheticDocument' { Invoke-Lab keys --allow $appName --title $title 'Insert+Tab' }
        }
        $phase = 'application-close'
        Invoke-Lab keys --allow $appName --title $title 'Alt+F4'
        Record 'application-close' 'info' 'Close key sent to synthetic window; process exit not asserted'
    } else {
        $phase = 'browser-startup'
        $chrome = @("$env:ProgramFiles\Google\Chrome\Application\chrome.exe","${env:ProgramFiles(x86)}\Google\Chrome\Application\chrome.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
        $edge = @("$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe","${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
        $browser = if ($Suite -in @('Chrome','ChromeModes','LargeDocument')) { $chrome } else { $edge }
        if (!$browser) { throw "Required browser $Suite not installed" }
        $html = Join-Path $diag 'web-fixture.html'
        '<!doctype html><html lang="en"><title>AllAloud Web CI</title><h1>Orchard heading</h1><p>Test page</p><a href="#end">Silver link</a><h2 id="end">Meadow heading</h2><button>Amber button</button><section role="region" aria-label="Cedar landmark"><p>Region content</p></section><main><table><caption>Quartz table</caption><tr><th>Fruit</th><th>Count</th></tr><tr><td>Pear</td><td>3</td></tr></table><ul><li>Juniper item</li><li>Maple item</li></ul><label>Indigo field<input type="text" oninput="document.title=&quot;AllAloud Web CI typed &quot;+this.value;document.getElementById(&quot;status&quot;).textContent=&quot;Cobalt update &quot;+this.value"></label><div id="status" role="status" aria-live="polite"></div><label><input type="checkbox">Ruby checkbox</label></main></html>' | Set-Content -Encoding utf8 $html
        if ($Suite -eq 'LargeDocument') {
            $body = [Text.StringBuilder]::new()
            [void]$body.Append('<!doctype html><html lang="en"><title>AllAloud Web CI</title><h1>Start workload sentinel</h1>')
            for ($i=0; $i -lt 5000; $i++) { [void]$body.Append("<p>Synthetic paragraph $i with repeatable text.</p>") }
            [void]$body.Append('<h2>End workload sentinel</h2></html>')
            $body.ToString() | Set-Content -Encoding utf8 $html
        }
        $profile = Join-Path $settings 'browser-profile'
        $browserProcess = Start-Process $browser -ArgumentList @('--no-first-run','--no-default-browser-check','--disable-background-networking','--force-renderer-accessibility',('--user-data-dir="' + $profile + '"'),('"' + ([uri]$html).AbsoluteUri + '"')) -PassThru
        $browserName = [IO.Path]::GetFileNameWithoutExtension($browser)
        Record 'browser-version' 'info' (Get-Item $browser).VersionInfo.FileVersion
        Wait-Front 'AllAloud Web CI'
        Start-Sleep -Seconds 3
        if ($Suite -eq 'LargeDocument') {
            for ($i=0; $i -lt 10; $i++) {
                Assert-Announcement ("large-start-{0:D2}" -f $i) 'Start\s+workload\s+sentinel' { Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'Ctrl+Home' }
                Assert-Announcement ("large-end-{0:D2}" -f $i) 'End\s+workload\s+sentinel' { Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'Ctrl+End' }
            }
        } elseif ($Suite -in @('ChromeModes','EdgeModes')) {
            Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'Ctrl+Home'
            Assert-Announcement 'forms-edit-navigation' 'Indigo\s+field' { Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'e' }
            # E may enter auto forms mode; Enter is harmless in the single input.
            Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'Enter'
            try {
                Assert-Announcement 'dynamic-live-region' 'Cobalt\s+update\s+q' { Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'q' }
            } catch {
                Record 'dynamic-live-region' 'failed' $_.Exception.Message
                $failed = $true
            }
            $phase = 'forms-input-delivered'
            Wait-Front 'AllAloud Web CI typed q'
            Record 'forms-input-delivered' 'passed' 'DOM input handler updated synthetic window title'
            Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'Escape' 'Ctrl+Home'
            Assert-Announcement 'browse-mode-restored' 'Orchard\s+heading|Meadow\s+heading' { Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'h' }
        } else {
        foreach ($case in @(
            @('web-heading-navigation','Orchard\s+heading|Meadow\s+heading','h'),
            @('web-link-navigation','Silver\s+link','u'),
            @('web-button-navigation','Amber\s+button','b'),
            @('web-table-navigation','Quartz\s+table|Fruit','t'),
            @('web-list-navigation','Juniper\s+item|list of 2|list.*2 items','l'),
            @('web-checkbox-navigation','Ruby\s+checkbox','x'),
            @('web-landmark-navigation','Cedar\s+landmark','r'),
            @('web-main-region','\bmain region\b','q'),
            @('web-form-navigation','Indigo\s+field','e')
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
    if (Test-Path $debug) {
        & $lab latency $debug 2>&1 | Out-File (Join-Path $diag 'runtime-latency.txt')
        if ($LASTEXITCODE -ne 0) { Record 'runtime-latency-report' 'failed' 'Built-in analyzer failed'; $failed = $true }
    }
    $expected = @('reader-startup','graceful-stop')
    if ($Suite -in @('Desktop','Performance','Storm')) {
        $expected += 'fixture-startup'
        if ($Suite -eq 'Storm') { $expected += @('storm-initial-focus','storm-input','storm-recovery-focus','storm-recovery-navigation') }
        else {
        $expected += @('window-title-hotkey','focused-button','tab-navigation','native-dialog','edit-focus')
        if ($Suite -eq 'Desktop') { $expected += @('checkbox-focus','checkbox-state','radio-focus','radio-selection','slider-focus','multiline-focus') }
        else { $expected += @(0..29 | ForEach-Object { "focus-sample-{0:D3}" -f $_ }) }
        }
    } elseif ($Suite -eq 'Advanced') {
        $expected += @('fixture-startup','native-text-focus','native-character','native-word','native-selection','native-multiline-focus','native-line','native-list-focus','native-list-next','native-tree-focus','native-tree-child','native-grid-focus','native-menu','native-menu-nested','native-menu-leaf')
    } elseif ($Suite -eq 'Recovery') {
        $expected += @('fixture-startup','recovery-initial-focus','fixture-close','fixture-restart','recovery-focus','recovery-navigation')
    } elseif ($Suite -eq 'Notepad') {
        $expected += @('application-startup','application-title','notepad-line')
    } elseif ($Suite -eq 'Explorer') {
        $expected += @('application-startup','application-title','explorer-selection')
    } elseif ($Suite -eq 'LargeDocument') {
        $expected += @(0..9 | ForEach-Object { "large-start-{0:D2}" -f $_; "large-end-{0:D2}" -f $_ })
    } elseif ($Suite -in @('ChromeModes','EdgeModes')) {
        $expected += @('forms-edit-navigation','dynamic-live-region','forms-input-delivered','browse-mode-restored')
    } else {
        $expected += @('web-heading-navigation','web-link-navigation','web-button-navigation','web-table-navigation','web-list-navigation','web-form-navigation','web-checkbox-navigation','web-landmark-navigation','web-main-region')
    }
    foreach ($name in $expected) {
        if ($name -notin @($results | ForEach-Object { $_.name })) { Record $name 'not-reached' 'Prerequisite or earlier dependent step failed'; $failed = $true }
    }
    ConvertTo-Json -InputObject @($results.ToArray()) -Depth 6 | Set-Content -Encoding utf8 (Join-Path $diag 'live-results.json')
}
if ($failed) { throw "$Suite validation failed; see $diag" }
