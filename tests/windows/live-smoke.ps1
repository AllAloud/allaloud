param([ValidateSet('Desktop','Chrome','Edge','Performance','Advanced','Recovery','Notepad','Explorer','ChromeModes','EdgeModes','LargeDocument','Storm','Profiles','OwnUi','Notification','Switch','Crash','Settings','Electron','Tauri','ChromeLandmarks','EdgeLandmarks','ChromeAddress','EdgeAddress','Protected','Chess','ChessHidden','Emergency','Console','Keyboard','TextReview','FirefoxProviders')][string]$Suite='Desktop',[string]$FixtureExecutable='')
$ErrorActionPreference = 'Stop'
$diag = (New-Item -ItemType Directory -Force "diagnostics/$Suite").FullName
$root = (Get-Location).Path
$reader = Join-Path $root 'target/release/okur.exe'
$lab = Join-Path $root 'target/release/okur-lab.exe'
$log = Join-Path $diag 'speech.jsonl'
$debug = Join-Path $diag 'reader-debug.txt'
$settings = Join-Path $env:RUNNER_TEMP ("allaloud-" + [guid]::NewGuid())
$readerTraceDirectory = $diag
if ($Suite -eq 'Protected') {
    $readerTraceDirectory = Join-Path $settings 'non-exported-traces'
    $log = Join-Path $readerTraceDirectory 'speech.jsonl'
    $debug = Join-Path $readerTraceDirectory 'reader-debug.txt'
}
$results = [Collections.Generic.List[object]]::new()
$readerProcess = $null
$readerStopped = $false
$fixtureProcess = $null
$browserProcess = $null
$applicationProcess = $null
$secondFixture = $null
$journal = Join-Path $diag 'fixture-events.jsonl'
$failed = $false
$phase = 'runner-session'
$fixtureShell = Join-Path $PSHOME 'pwsh.exe'
. (Join-Path $PSScriptRoot 'runner-preflight.ps1')
. (Join-Path $PSScriptRoot 'native-environment.ps1')
$fixtureApp = [IO.Path]::GetFileNameWithoutExtension($fixtureShell)
$clock = [Diagnostics.Stopwatch]::StartNew()
function Record([string]$Name,[string]$Status,[string]$Detail,[hashtable]$Metrics=@{}) {
    $results.Add(@{name=$Name;status=$Status;detail=$Detail;metrics=$Metrics})
    Write-Host "[$Status] $Name - $Detail"
}
function Invoke-Lab {
    if ($args.Count -gt 0 -and $args[0] -eq 'keys') {
        $titleIndex = [Array]::IndexOf($args,'--title')
        $allowIndex = [Array]::IndexOf($args,'--allow')
        if ($titleIndex -ge 0 -and $allowIndex -ge 0) {
            $targetTitle = [string]$args[$titleIndex+1]
            $allowed = ([string]$args[$allowIndex+1]).Split(',')
            $actual = Get-LabForeground
            if ($actual.process -notin $allowed -or $actual.title -notlike "*$targetTitle*") {
                $repair = Invoke-LabDesktopPreflight (Join-Path $diag 'foreground.jsonl')
                if ($repair -ne 'observe') {
                    Wait-Front $targetTitle
                    $actual = Get-LabForeground
                    if ($actual.process -notin $allowed -or $actual.title -notlike "*$targetTitle*") {
                        throw 'Known-popup recovery did not restore the intended window'
                    }
                    Record 'runner-popup-recovery' 'info' "Before key delivery: $repair"
                }
            }
            if ($fixtureApp -in $allowed -and $allowed.Count -eq 1 -and $fixtureProcess) {
                $ids=@($fixtureProcess.Id)
                if ($secondFixture) {$ids+=@($secondFixture.Id)}
                $actual=Get-LabForeground
                if ($actual.pid -notin $ids) { throw 'Synthetic fixture process identity mismatch before input' }
            }
        }
    }
    & $lab @args 2>&1 | Tee-Object -FilePath (Join-Path $diag 'lab-commands.txt') -Append | Out-Host
    if ($LASTEXITCODE -ne 0) {
        $actual = Get-LabForeground
        @{phase=$phase; command=($args -join ' '); foreground=$actual} |
            ConvertTo-Json -Compress -Depth 4 | Add-Content (Join-Path $diag 'input-refusals.jsonl')
        throw "Lab failed: $args"
    }
}
# Probe a provider in a bounded child process without allocating a console window.
# A redirected Start-Process without this isolation displaced the target on both architectures.
function Invoke-LabProbe([string[]]$Arguments,[string]$Output,[string]$ErrorOutput,[int]$TimeoutMs=10000) {
    $info=[Diagnostics.ProcessStartInfo]::new()
    $info.FileName=$lab
    $info.UseShellExecute=$false
    $info.CreateNoWindow=$true
    $info.RedirectStandardOutput=$true
    $info.RedirectStandardError=$true
    foreach ($arg in $Arguments) { $info.ArgumentList.Add($arg) }
    $process=[Diagnostics.Process]::Start($info)
    try {
        $stdout=$process.StandardOutput.ReadToEndAsync()
        $stderr=$process.StandardError.ReadToEndAsync()
        $finished=$process.WaitForExit($TimeoutMs)
        if (!$finished) {
            $process.Kill($true)
            if (!$process.WaitForExit(3000)) {throw 'Provider diagnostic process could not be stopped'}
        }
        [IO.File]::WriteAllText($Output,$stdout.GetAwaiter().GetResult())
        [IO.File]::WriteAllText($ErrorOutput,$stderr.GetAwaiter().GetResult())
        return @{timed_out=!$finished; exit_code=$process.ExitCode}
    } finally {$process.Dispose()}
}
function Read-Speech {
    if (Test-Path $log) {
        foreach ($line in Get-Content $log) {
            try { $entry = ConvertFrom-Json $line -ErrorAction Stop; if ($entry.kind -eq 'speak') { $entry } } catch {}
        }
    }
}
function Wait-Condition([scriptblock]$Condition,[string]$Description,[int]$Seconds=15) {
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    do { if (& $Condition) { return }; Start-Sleep -Milliseconds 100 } while ($deadline.Elapsed.TotalSeconds -lt $Seconds)
    throw "Timed out: $Description"
}
function Read-FixtureEvents {
    if (Test-Path $journal) {
        foreach ($line in Get-Content $journal) {
            try { ConvertFrom-Json $line -ErrorAction Stop } catch {}
        }
    }
}
function Start-TestFixture([string]$Script,[string]$Suffix='fixture',[string]$Title='', [string[]]$Extra=@()) {
    $path = Join-Path $root "tests/windows/$Script"
    $argsForFixture = @('-NoProfile','-STA','-ExecutionPolicy','Bypass','-File',('"' + $path + '"'),'-Journal',('"' + $journal + '"'))
    if ($Title) { $argsForFixture += @('-Title',('"' + $Title + '"')) }
    $argsForFixture += $Extra
    $process = Start-Process $fixtureShell -ArgumentList $argsForFixture -NoNewWindow -PassThru -RedirectStandardOutput (Join-Path $diag "$Suffix-stdout.txt") -RedirectStandardError (Join-Path $diag "$Suffix-stderr.txt")
    [void](Write-LabProcessArchitecture "fixture-$Suffix" $process.Id (Join-Path $diag 'process-architecture.jsonl'))
    return $process
}
function Assert-Announcement([string]$Name,[string]$Pattern,[scriptblock]$Action) {
    $script:phase = $Name
    $before = @(Read-Speech).Count
    $fixtureBefore = @(Read-FixtureEvents).Count
    $repairBefore = @($results | Where-Object name -eq 'runner-popup-recovery').Count
    $initialForeground = Get-LabForeground
    $start = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    $observedForeground = [Collections.Generic.List[object]]::new()
    $foregroundState = @{handle=$initialForeground.handle}
    $observedForeground.Add(@{t_ms=$start; foreground=$initialForeground})
    try {
        & $Action
        Wait-Condition {
            $current = Get-LabForeground
            if ($current.handle -ne $foregroundState.handle) {
                $observedForeground.Add(@{t_ms=[DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds(); foreground=$current})
                # Avoid repeatedly journaling the same changed handle while polling.
                $foregroundState.handle = $current.handle
            }
            ((@(Read-Speech) | Select-Object -Skip $before | Where-Object { $_.t_ms -ge $start } | ForEach-Object text) -join ' ') -match $Pattern
        } $Name
    } catch {
        $finalForeground = Get-LabForeground
        $observedForeground.Add(@{t_ms=[DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds();foreground=$finalForeground})
        $delivered = @(Read-FixtureEvents | Select-Object -Skip $fixtureBefore | Where-Object { $_.kind -eq 'focus' -and $_.control -match $Pattern })
        @{name=$Name;start_ms=$start;end_ms=[DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
          foreground_observations=@($observedForeground.ToArray());matching_fixture_focus_count=$delivered.Count
          matching_fixture_focus_ms=@($delivered | ForEach-Object t_ms);speech_count=@(Read-Speech | Select-Object -Skip $before).Count} |
            ConvertTo-Json -Depth 7 -Compress | Add-Content -Encoding utf8 (Join-Path $diag 'announcement-failures.jsonl')
        throw
    }
    $fresh = @(Read-Speech | Select-Object -Skip $before | Where-Object { $_.t_ms -ge $start })
    $matching = @($fresh | Where-Object { $_.text -match $Pattern })
    $latency = if ($matching.Count -gt 0) { [long]$matching[0].t_ms - $start } else { $null }
    $readerProcess.Refresh()
    if ($Name -like 'focus-sample-*' -or $Name -eq 'fixture-initial-tab') {
        Wait-Condition { @(Read-FixtureEvents | Select-Object -Skip $fixtureBefore | Where-Object { $_.kind -eq 'focus' -and $_.control -match $Pattern }).Count -gt 0 } 'independent fixture focus'
    }
    $fixtureFocus = @(Read-FixtureEvents | Select-Object -Skip $fixtureBefore | Where-Object { $_.kind -eq 'focus' -and $_.control -match $Pattern })
    $focusLatency = $null
    if ($Name -like 'focus-sample-*') {
        if ($fixtureFocus.Count -ne 1) { throw "Expected exactly one independent fixture focus event, got $($fixtureFocus.Count)" }
        if ($matching.Count -eq 0) { throw 'Expected a matching individual speech log record' }
        $focusLatency = [long]$matching[0].t_ms - [long]$fixtureFocus[0].t_ms
        if ($focusLatency -lt 0) { $focusLatency = $null }
    }
    $repairedDuringAction = @($results | Where-Object name -eq 'runner-popup-recovery').Count -gt $repairBefore
    Record $Name 'passed' (($fresh | ForEach-Object text) -join ' | ') @{
        command_to_speech_log_ms=$latency; matching_entries=$matching.Count; runner_repair_during_action=$repairedDuringAction
        fixture_focus_to_speech_log_ms=$focusLatency; fixture_matching_focus_events=$fixtureFocus.Count
        foreground_changed_during_observation=($observedForeground.Count -gt 1)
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
        [void](Invoke-LabDesktopPreflight (Join-Path $diag 'foreground.jsonl'))
        $out = & $lab front $Title 2>&1
        $code = $LASTEXITCODE
        $out | Out-File (Join-Path $diag 'window-lookup.txt') -Append
        $code -eq 0
    } "foreground window $Title" 40
}
# Wait for reader publication as well as the intended native foreground.
# The hosted WSL popup can appear *during* capture, not only before key injection.
function Wait-LabPage([string]$Title,[string]$App,[string]$SummaryPattern,[int]$Seconds=60) {
    Wait-Condition {
        $current = Get-LabForeground
        if ($current.process -ne $App -or $current.title -notlike "*$Title*") {
            $repair = Invoke-LabDesktopPreflight (Join-Path $diag 'foreground.jsonl')
            if ($repair -ne 'observe') {
                Wait-Front $Title
                Record 'runner-popup-recovery' 'info' "During page readiness: $repair"
            }
            return $false
        }
        $loaded = (Get-Content -Raw $debug) -match ('page loaded title=' + [regex]::Escape($Title))
        $summary = ((Read-Speech | ForEach-Object text) -join ' ') -match $SummaryPattern
        $loaded -and $summary
    } "reader published virtual buffer for $Title in intended foreground" $Seconds
}
function Stop-Reader {
    if ($script:readerStopped) { return }
    if (!$readerProcess) { Record 'graceful-stop' 'blocked' 'Reader was not started'; return }
    $readerProcess.Refresh()
    if ($readerProcess.HasExited) { throw "Reader exited unexpectedly: $($readerProcess.ExitCode)" }
    & $reader quit
    if ($LASTEXITCODE -ne 0) { throw 'Reader quit command failed' }
    Wait-Condition { $readerProcess.Refresh(); $readerProcess.HasExited } 'reader graceful stop'
    if ($readerProcess.ExitCode -ne 0) { throw "Reader exited with $($readerProcess.ExitCode)" }
    $script:readerStopped = $true
    Record 'graceful-stop' 'passed' 'Reader exited'
}
function Start-LabReader([string]$Layout='desktop',[string]$Name='reader-startup') {
    $script:phase = $Name
    $start = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    $readerArgs = @('run','--engine','no-speech','--keyboard-layout',$Layout,'--typing-echo','characters','--settings',('"' + $settings + '"'),'--speech-log',('"' + $log + '"'),'--debug-log',('"' + $debug + '"'))
    if ($Suite -in @('LargeDocument','Electron','Tauri')) { $readerArgs += @('--set','read_page_on_load=false') }
    if ($Suite -in @('Chrome','Edge')) { $readerArgs += @('--set','web_verbosity=medium') }
    if ($Suite -in @('ChromeLandmarks','EdgeLandmarks')) { $readerArgs += @('--set','web_verbosity=high') }
    New-Item -ItemType Directory -Force $readerTraceDirectory | Out-Null
    $script:readerProcess = Start-Process $reader -ArgumentList $readerArgs -NoNewWindow -PassThru -RedirectStandardOutput (Join-Path $readerTraceDirectory "$Name-stdout.txt") -RedirectStandardError (Join-Path $readerTraceDirectory "$Name-stderr.txt")
    $native = Write-LabProcessArchitecture 'reader' $readerProcess.Id (Join-Path $diag 'process-architecture.jsonl')
    try {
        Wait-Condition {
            $readerProcess.Refresh()
            if ($readerProcess.HasExited) { throw "Reader exited: $($readerProcess.ExitCode)" }
            (Test-Path $debug) -and ((Get-Content -Raw $debug) -match 'keyboard hook installed successfully')
        } 'reader keyboard hook initialization'
    } catch {
        $readerProcess.Refresh()
        $stage = if (Test-Path $debug) {
            Get-Content $debug | Select-String 'Windows event registration stage=' | Select-Object -Last 1 -ExpandProperty Line
        }
        # Only registration stage, architecture and process status; never copy protected content.
        @{phase=$Name;pid=$readerProcess.Id;elapsed_ms=([DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()-$start)
          exited=$readerProcess.HasExited;exit_code=if ($readerProcess.HasExited) {$readerProcess.ExitCode} else {$null}
          last_registration_stage=$stage;foreground=(Get-LabForeground)} |
            ConvertTo-Json -Depth 5 | Set-Content -Encoding utf8 (Join-Path $diag "$Name-failure.json")
        throw
    }
    if ($native.emulated) { throw 'Reader is running under emulation' }
    Record $Name 'passed' 'Keyboard hook installed; not audible readiness' @{launch_to_hook_observed_ms=([DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()-$start)}
}

try {
    if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
        throw 'Automated desktop harness is restricted to disposable GitHub-hosted runners'
    }
    $session = (Get-Process -Id $PID).SessionId
    Record 'runner-session' 'info' "Session=$session UserInteractive=$([Environment]::UserInteractive) Architecture=$env:PROCESSOR_ARCHITECTURE Image=$env:ImageVersion"
    if ($session -eq 0 -or ![Environment]::UserInteractive) { throw 'Runner lacks an interactive Windows session' }
    Write-LabEnvironment (Join-Path $diag 'native-environment.json')
    [void](Invoke-LabDesktopPreflight (Join-Path $diag 'foreground.jsonl'))
    New-Item -ItemType Directory -Force $settings | Out-Null
    $layout = if ($Suite -eq 'Profiles') { 'laptop' } else { 'desktop' }
    Start-LabReader $layout
    if ($Suite -in @('Desktop','Performance','Storm')) {
        $phase = 'fixture-startup'
        $fixturePath = Join-Path $root 'tests/windows/desktop-fixture.ps1'
        # Use the same native PowerShell as the runner; log architecture and window lifecycle.
        $shell = $fixtureShell
        $fixtureProcess = Start-TestFixture 'desktop-fixture.ps1'
        Wait-Front 'AllAloud CI Window'
        Record 'fixture-startup' 'passed' "PID=$($fixtureProcess.Id) Session=$($fixtureProcess.SessionId)"
        Start-Sleep -Seconds 1
        if ($Suite -ne 'Storm') {
            Assert-Announcement 'fixture-initial-tab' 'Beta\s+action' { Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' 'Tab' }
            Assert-Announcement 'fixture-initial-backtab' 'Alpha\s+action' { Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' 'Shift+Tab' }
        }
        if ($Suite -eq 'Storm') {
            Assert-Announcement 'storm-initial-focus' 'Alpha\s+action' { Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' 'Insert+Tab' }
            $phase = 'storm-input'
            $before = @(Read-Speech).Count
            $focusBefore = @(Read-FixtureEvents).Count
            $start = $clock.Elapsed.TotalMilliseconds
            $keys = @(1..100 | ForEach-Object { 'Tab'; 'Shift+Tab' })
            Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' @keys
            Start-Sleep -Seconds 2
            $fresh = @(Read-Speech | Select-Object -Skip $before)
            $actual = @($fresh | Where-Object { $_.text -match 'Alpha\s+action|Beta\s+action' })
            $delivered = @(Read-FixtureEvents | Select-Object -Skip $focusBefore | Where-Object { $_.kind -eq 'focus' -and $_.control -in @('Alpha action','Beta action') })
            $expectedSequence = @(1..100 | ForEach-Object { 'Beta action'; 'Alpha action' })
            $deliveredSequence = @($delivered | ForEach-Object control)
            if (($deliveredSequence -join '|') -cne ($expectedSequence -join '|')) {
                Record 'storm-delivery' 'failed' 'Fixture focus order/count differs from intended input' @{intended=200; delivered=$delivered.Count}
                $failed = $true
            } else { Record 'storm-delivery' 'passed' 'Independent fixture recorded all focus transitions' @{intended=200; delivered=$delivered.Count} }
            $readerProcess.Refresh()
            Record 'storm-input' 'passed' '200 guarded key chords delivered; speech count is observational, not a required one-to-one mapping' @{
                intended_keys=200; delivered_focus_events=$delivered.Count; observed_matching_speech_entries=$actual.Count; elapsed_ms=($clock.Elapsed.TotalMilliseconds-$start)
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
            try { Assert-Announcement 'slider-value' '(?<!\d)10(?!\d)' { Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' 'Right' } }
            catch {
                Record 'slider-value' 'failed' $_.Exception.Message; $failed = $true
                & $lab focus 2>&1 | Out-File (Join-Path $diag 'slider-focus-after-change.json')
            }
            $phase = 'slider-value-delivered'
            Wait-Condition { @(Read-FixtureEvents | Where-Object { $_.kind -eq 'value' -and $_.control -eq 'Eta slider' -and $_.value -eq '10' }).Count -gt 0 } 'slider value 10'
            Record 'slider-value-delivered' 'passed' 'Fixture independently observed value 10'
            Start-Sleep -Milliseconds 500
            try { Assert-Announcement 'slider-paced-value' '(?<!\d)20(?!\d)' { Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' 'Right' } }
            catch { Record 'slider-paced-value' 'failed' $_.Exception.Message; $failed = $true }
            $phase = 'slider-paced-value-delivered'
            Wait-Condition { @(Read-FixtureEvents | Where-Object { $_.kind -eq 'value' -and $_.control -eq 'Eta slider' -and $_.value -eq '20' }).Count -gt 0 } 'slider value 20'
            Record 'slider-paced-value-delivered' 'passed' 'Fixture independently observed value 20'
            Assert-Announcement 'multiline-focus' 'Theta\s+document' { Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' 'Tab' }
        } else {
            Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' 'Shift+Tab' 'Shift+Tab'
            for ($i=0; $i -lt 30; $i++) {
                $key = if ($i % 2 -eq 0) { 'Tab' } else { 'Shift+Tab' }
                $pattern = if ($i % 2 -eq 0) { 'Beta\s+action' } else { 'Alpha\s+action' }
                $preflight = Invoke-LabDesktopPreflight (Join-Path $diag 'foreground.jsonl')
                if ($preflight -ne 'observe') {
                    Wait-Front 'AllAloud CI Window'
                    Record 'runner-popup-recovery' 'info' "Before paced sample: $preflight"
                }
                Assert-Announcement ("focus-sample-{0:D3}" -f $i) $pattern { Invoke-Lab keys --allow $fixtureApp --title 'AllAloud CI Window' $key }
            }
        }
        }
    } elseif ($Suite -eq 'FirefoxProviders') {
        $phase='firefox-installed'
        $firefox=@("$env:ProgramFiles\Mozilla Firefox\firefox.exe","${env:ProgramFiles(x86)}\Mozilla Firefox\firefox.exe") | Where-Object {Test-Path $_} | Select-Object -First 1
        if (!$firefox) {
            Record $phase 'blocked' 'Firefox executable not installed on this runner; no Chromium substitute'
            throw 'Firefox environment unavailable'
        }
        $version=(Get-Item $firefox).VersionInfo.FileVersion
        Record $phase 'passed' "Firefox $version installed"
        $phase='firefox-foreground'
        $profile=Join-Path $settings 'firefox-profile'
        New-Item -ItemType Directory -Force $profile | Out-Null
        # Isolated disposable profile; no persistent/global accessibility configuration.
        @('user_pref("accessibility.force_disabled", 0);',
          'user_pref("browser.aboutwelcome.enabled", false);',
          'user_pref("browser.shell.checkDefaultBrowser", false);',
          'user_pref("browser.startup.homepage_override.mstone", "ignore");') |
            Set-Content -Encoding ascii (Join-Path $profile 'user.js')
        $html=Join-Path $diag 'firefox-fixture.html'
        '<!doctype html><html lang="en"><title>AllAloud Firefox CI</title><h1>Firefox synthetic heading</h1><label>Firefox synthetic edit<input id="fixtureEdit" autofocus oninput="document.title=&quot;AllAloud Firefox CI typed &quot;+this.value"></label><button>Firefox synthetic button</button><script>const edit=document.getElementById("fixtureEdit");const timer=setInterval(()=>{if(edit.value){clearInterval(timer);return;}document.title=(document.hasFocus()&&document.activeElement===edit)?"AllAloud Firefox CI ready":"AllAloud Firefox CI";},100);setTimeout(()=>clearInterval(timer),30000);</script></html>' | Set-Content -Encoding utf8 $html
        $browserProcess=Start-Process $firefox -ArgumentList @('-no-remote','-new-instance','-profile',('"' + $profile + '"'),('"' + ([uri]$html).AbsoluteUri + '"')) -PassThru
        Wait-Front 'AllAloud Firefox CI'
        try {
            Wait-Condition {
                $f=Get-LabForeground
                $f.process -eq 'firefox' -and $f.title -match '^AllAloud Firefox CI ready(?:\s+[-—].*)?$'
            } 'Firefox DOM focus readiness (not title alone)' 30
        } catch {
            Record $phase 'blocked' 'Firefox local page did not independently confirm document focus; onboarding or foreground prerequisite not established'
            throw
        }
        $firefoxTarget=Get-LabForeground
        [void](Write-LabProcessArchitecture 'browser-foreground' $firefoxTarget.pid (Join-Path $diag 'process-architecture.jsonl'))
        Record $phase 'passed' 'Firefox local fixture independently confirmed DOM edit focus and Win32 foreground'
        $phase='firefox-uia-focus'
        $uiaOut=Join-Path $diag 'firefox-uia-focus.json'
        $uiaProbe=Invoke-LabProbe @('focus') $uiaOut (Join-Path $diag 'firefox-uia-stderr.txt')
        $afterProbe=Get-LabForeground
        if ($afterProbe.pid -ne $firefoxTarget.pid -or $afterProbe.handle -ne $firefoxTarget.handle -or $afterProbe.title -ne $firefoxTarget.title) {throw 'Firefox target changed during UIA probe'}
        $f=if (!$uiaProbe.timed_out -and $uiaProbe.exit_code -eq 0) {Get-Content -Raw $uiaOut | ConvertFrom-Json}
        if ($f -and $f.name -match 'Firefox synthetic edit' -and $f.control_type -eq 50004 -and $f.in_document) {
            Record $phase 'passed' 'UIA independently reports synthetic document edit'
        } else {
            Record $phase 'blocked' 'Expected UIA document edit not observed; cannot infer missing provider support from one focused-object probe'
        }
        $phase='firefox-ia2-interface'
        $probeOut=Join-Path $diag 'firefox-ia2-probe.jsonl'
        $probe=Invoke-LabProbe @('ia2-probe') $probeOut (Join-Path $diag 'firefox-ia2-stderr.txt')
        if ($probe.timed_out) {
            Record $phase 'blocked' 'Direct IA2 interface probe exceeded bounded deadline'
        } else {
            $afterProbe=Get-LabForeground
            if ($afterProbe.pid -ne $firefoxTarget.pid -or $afterProbe.handle -ne $firefoxTarget.handle -or $afterProbe.title -ne $firefoxTarget.title) {throw 'Firefox target changed during IA2 probe'}
            if ($probe.exit_code -ne 0) {throw 'IA2 probe execution failed'}
            $facts=@(Get-Content $probeOut | ForEach-Object {ConvertFrom-Json $_})
            if (@($facts | Where-Object {$_.probe.ia2 -eq $true}).Count) {
                Record $phase 'passed' 'Actual IServiceProvider::QueryService yielded IAccessible2 on a Firefox HWND; only interface availability'
            } else {
                Record $phase 'blocked' 'IA2 not observed on directly probed window objects; descendants not qualified'
            }
        }
        $phase='firefox-dom-input'
        # No provider fallback can turn this into a Firefox reader-navigation pass.
        $beforeInput=Get-LabForeground
        if ($beforeInput.pid -ne $firefoxTarget.pid -or $beforeInput.handle -ne $firefoxTarget.handle -or $beforeInput.title -ne $firefoxTarget.title) {throw 'Firefox fixture identity changed before input'}
        Invoke-Lab keys --allow 'firefox' --title 'AllAloud Firefox CI' 'h' '1' '2' '3'
        Wait-Condition { (Get-LabForeground).title -match '^AllAloud Firefox CI typed h123(?:\s+[-—].*)?$' } 'Firefox DOM input exact value'
        Record $phase 'passed' 'Actual synthetic DOM input handler published exact h123'
        Record 'firefox-ia2-document' 'not-run' 'Existing full IA2 document capture depends on Chromium render HWND; Firefox native adapter is W1-WINDOWS scope'
        # Optional provider availability probes remain visibly blocked, not passed.
    } elseif ($Suite -eq 'Keyboard') {
        $phase='keyboard-fixture-ready'
        $title='AllAloud Keyboard CI'
        $fixtureProcess=Start-TestFixture 'keyboard-fixture.ps1'
        Wait-Front $title
        Wait-Condition { @(Read-FixtureEvents | Where-Object { $_.kind -eq 'ready' -and $_.pid -eq $fixtureProcess.Id }).Count -eq 1 } 'keyboard fixture readiness'
        Record $phase 'passed' 'Independent keyboard fixture starts in editable control'
        $phase='keyboard-printable-pairs'
        $before=@(Read-FixtureEvents).Count
        Invoke-Lab keys --allow $fixtureApp --title $title 'a' 'b'
        Wait-Condition { @(Read-FixtureEvents | Select-Object -Skip $before | Where-Object { $_.kind -eq 'text' -and $_.value -ceq 'ab' }).Count -eq 1 } 'actual printable text'
        Wait-Condition { @(Read-FixtureEvents | Select-Object -Skip $before | Where-Object { $_.kind -eq 'key-up' -and $_.value -eq 'B' }).Count -eq 1 } 'last printable key released'
        $keys=@(Read-FixtureEvents | Select-Object -Skip $before | Where-Object kind -in @('key-down','key-up'))
        $sequence=@($keys | ForEach-Object { "$($_.kind):$($_.value)" }) -join ','
        if ($sequence -cne 'key-down:A,key-up:A,key-down:B,key-up:B') { throw 'Ordinary printable key delivery was not paired exactly' }
        Record $phase 'passed' 'Exact native text and one down/up for each ordinary key'
        $phase='keyboard-repeat-pairs'
        $before=@(Read-FixtureEvents).Count
        Invoke-Lab keys --allow $fixtureApp --title $title 'down:c' 'down:c' 'up:c'
        Wait-Condition { @(Read-FixtureEvents | Select-Object -Skip $before | Where-Object { $_.kind -eq 'key-up' -and $_.value -eq 'C' }).Count -eq 1 } 'repeat key release'
        $events=@(Read-FixtureEvents | Select-Object -Skip $before)
        $sequence=@($events | Where-Object kind -in @('key-down','key-up') | ForEach-Object { "$($_.kind):$($_.value)" }) -join ','
        if ($sequence -cne 'key-down:C,key-down:C,key-up:C' -or @($events | Where-Object { $_.kind -eq 'text' -and $_.value -ceq 'abcc' }).Count -ne 1) {
            throw 'Repeated synthetic key did not produce exact text and two downs/one up'
        }
        Record $phase 'passed' 'Independent application observed abcc and paired repeat release'
        $phase='keyboard-selection-effect'
        $before=@(Read-FixtureEvents).Count
        Invoke-Lab keys --allow $fixtureApp --title $title 'Home' 'Shift+End'
        Wait-Condition { @(Read-FixtureEvents | Select-Object -Skip $before | Where-Object { $_.kind -eq 'selection' -and $_.value -eq '0:4' }).Count -ge 1 } 'actual selection range'
        Record $phase 'passed' 'Native text selection covers exactly four synthetic characters'
        $phase='keyboard-selection-replacement'
        $before=@(Read-FixtureEvents).Count
        Invoke-Lab keys --allow $fixtureApp --title $title 'd'
        Wait-Condition { @(Read-FixtureEvents | Select-Object -Skip $before | Where-Object { $_.kind -eq 'text' -and $_.value -ceq 'd' }).Count -eq 1 } 'actual selection replacement'
        Record $phase 'passed' 'Exact selected text replaced by one ordinary key'
        $phase='keyboard-shortcuts'
        $before=@(Read-FixtureEvents).Count
        Invoke-Lab keys --allow $fixtureApp --title $title 'F8' 'Escape'
        Wait-Condition {
            $actual=@(Read-FixtureEvents | Select-Object -Skip $before | Where-Object kind -eq 'shortcut' | ForEach-Object value)
            ($actual -join ',') -ceq 'F8,Escape'
        } 'actual application shortcut effects'
        Record $phase 'passed' 'Application F8 and Escape reached independent handler in order'
        $phase='keyboard-native-action-focus'
        $before=@(Read-FixtureEvents).Count
        Invoke-Lab keys --allow $fixtureApp --title $title 'Tab'
        Wait-Condition { @(Read-FixtureEvents | Select-Object -Skip $before | Where-Object { $_.kind -eq 'focus' -and $_.control -eq 'action' }).Count -eq 1 } 'actual native button focus'
        Record $phase 'passed' 'Fixture confirms Tab moved to enabled button'
        $phase='keyboard-uia-focus'
        $foreground=Get-LabForeground
        if ($foreground.pid -ne $fixtureProcess.Id -or $foreground.title -ne $title) { throw 'UIA probe target lost foreground' }
        $uiaOut=Join-Path $diag 'keyboard-uia-focus.json'
        $probe=Invoke-LabProbe @('focus') $uiaOut (Join-Path $diag 'keyboard-uia-stderr.txt')
        if ($probe.timed_out -or $probe.exit_code -ne 0) {throw 'Bounded UIA focus probe failed'}
        $f=Get-Content -Raw $uiaOut | ConvertFrom-Json
        if ($f.name -ne 'Ownership action' -or $f.control_type -ne 50000 -or $f.in_document -ne $false) {
            throw 'UIA did not independently report the expected native button'
        }
        if ((Get-LabForeground).pid -ne $fixtureProcess.Id) { throw 'UIA probe target changed during acquisition' }
        Record $phase 'passed' 'UIA focus name and native button control type verified; not evidence of MSAA'
        $phase='keyboard-msaa-focus'
        $msaaOut=Join-Path $diag 'keyboard-msaa-focus.json'
        $msaaErr=Join-Path $diag 'keyboard-msaa-stderr.txt'
        if ((Get-LabForeground).pid -ne $fixtureProcess.Id) { throw 'MSAA probe target lost foreground' }
        $probe=Invoke-LabProbe @('msaa-focus') $msaaOut $msaaErr
        if ($probe.timed_out) {
            Record $phase 'blocked' 'Bounded MSAA probe timed out; no fallback substituted'
            $failed=$true
        } else {
            if ((Get-LabForeground).pid -ne $fixtureProcess.Id) { throw 'MSAA probe target changed during acquisition' }
            if ($probe.exit_code -ne 0) { throw 'MSAA probe execution failed' }
            $data=Get-Content -Raw $msaaOut | ConvertFrom-Json
            if ($null -eq $data.msaa.name -or $null -eq $data.msaa.role -or $null -eq $data.msaa.states) {
                Record $phase 'blocked' 'Direct MSAA focus facts unavailable; UIA conversion does not count'
                $failed=$true
            } elseif ($data.msaa.name -cne 'Ownership action' -or $data.msaa.role -ne 43 -or (($data.msaa.states -band 4) -eq 0)) {
                Record $phase 'failed' 'Direct MSAA name, pushbutton role or focused state disagreed with fixture'
                $failed=$true
            } else {
                Record $phase 'passed' 'Direct IAccessible name, pushbutton role and focused state verified; not an MSAA-only production path claim'
            }
        }
        $phase='keyboard-button-activation'
        $before=@(Read-FixtureEvents).Count
        Invoke-Lab keys --allow $fixtureApp --title $title 'Space'
        Wait-Condition { @(Read-FixtureEvents | Select-Object -Skip $before | Where-Object { $_.kind -eq 'activation' -and $_.control -eq 'action' }).Count -eq 1 } 'actual button activation'
        Record $phase 'passed' 'Independent button handler activated once'
        $phase='keyboard-disabled-skipped'
        $before=@(Read-FixtureEvents).Count
        Invoke-Lab keys --allow $fixtureApp --title $title 'Tab'
        Wait-Condition { @(Read-FixtureEvents | Select-Object -Skip $before | Where-Object { $_.kind -eq 'focus' -and $_.control -eq 'readonly' }).Count -eq 1 } 'disabled control skipped'
        Record $phase 'passed' 'Actual Tab skipped disabled button and focused readonly edit'
        $phase='keyboard-readonly-unchanged'
        Invoke-Lab keys --allow $fixtureApp --title $title 'a' 'b'
        $before=@(Read-FixtureEvents).Count
        Invoke-Lab keys --allow $fixtureApp --title $title 'Shift+Tab'
        Wait-Condition { @(Read-FixtureEvents | Select-Object -Skip $before | Where-Object { $_.kind -eq 'focus' -and $_.control -eq 'action' }).Count -eq 1 } 'actual reverse focus'
        if (@(Read-FixtureEvents | Where-Object kind -in @('unexpected-change','unexpected-activation')).Count) { throw 'Read-only or disabled control changed' }
        Record $phase 'passed' 'No read-only text mutation or disabled activation; reverse Tab reached action'
        $phase='keyboard-reverse-tab'
        $before=@(Read-FixtureEvents).Count
        Invoke-Lab keys --allow $fixtureApp --title $title 'Shift+Tab'
        Wait-Condition { @(Read-FixtureEvents | Select-Object -Skip $before | Where-Object { $_.kind -eq 'focus' -and $_.control -eq 'edit' }).Count -eq 1 } 'actual editable focus'
        Record $phase 'passed' 'Actual reverse Tab returned to edit'
        $before=@(Read-FixtureEvents).Count
        Assert-Announcement 'keyboard-reader-title-command' 'AllAloud Keyboard CI' { Invoke-Lab keys --allow $fixtureApp --title $title 'Insert+T' }
        $phase='keyboard-reader-command-no-edit'
        if (@(Read-FixtureEvents | Select-Object -Skip $before | Where-Object kind -eq 'text').Count) { throw 'Reader title chord modified application text' }
        Record $phase 'passed' 'Reader title feedback without synthetic application text mutation'
    } elseif ($Suite -eq 'TextReview') {
        $phase='text-review-ready'
        $title='AllAloud Text Review CI'
        $fixtureProcess=Start-TestFixture 'text-review-fixture.ps1'
        Wait-Front $title
        Wait-Condition { @(Read-FixtureEvents | Where-Object { $_.kind -eq 'ready' -and $_.pid -eq $fixtureProcess.Id }).Count -eq 1 } 'text fixture ready'
        Record $phase 'passed' 'Independent native RichEdit and read-only fixture ready'
        $initial="First line`nA😀é אב نَ`nLast line"
        # Observe the actual target after a single native Tab before sending
        # any editing chord. Focus capture can overlap the next input, and
        # a runner foreground displacement must never qualify another window.
        function Check-TextFocus([string]$Name,[string]$Control,[string]$Label) {
            $script:phase=$Name
            $original=Get-LabForeground
            if ($original.pid -ne $fixtureProcess.Id -or !$original.handle) {throw 'Original text fixture foreground unavailable'}
            $before=@(Read-FixtureEvents).Count
            $debugBefore=@(Get-Content $debug).Count
            $speechBefore=@(Read-Speech).Count
            $started=[DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
            $marker='focus event role=Edit name=Some("{0}")' -f $Label
            Invoke-Lab keys --allow $fixtureApp --title $title 'Tab'
            Wait-Condition {
                $current=Get-LabForeground
                if ($current.pid -ne $fixtureProcess.Id -or $current.handle -ne $original.handle) {
                    @{phase=$Name;expected_pid=$fixtureProcess.Id;expected_handle=$original.handle;foreground=$current} |
                        ConvertTo-Json -Compress -Depth 4 | Add-Content -Encoding utf8 (Join-Path $diag 'text-focus-refusals.jsonl')
                    throw 'Original fixture foreground displaced during text focus transition; no input replay'
                }
                $events=@(Read-FixtureEvents | Select-Object -Skip $before | Where-Object {
                    $_.kind -eq 'focus' -and $_.pid -eq $fixtureProcess.Id -and $_.control -ceq $Control
                })
                if ($events.Count -gt 1) {throw 'Repeated original fixture focus transition'}
                $published=@(Get-Content $debug | Select-Object -Skip $debugBefore | Where-Object { $_.Contains($marker) })
                $spoken=@(Read-Speech | Select-Object -Skip $speechBefore | Where-Object {
                    $_.t_ms -ge $started -and $_.text.Contains($Label)
                })
                $events.Count -eq 1 -and $published.Count -ge 1 -and $spoken.Count -ge 1
            } 'independent fixture focus and fresh native reader focus feedback'
            Record $Name 'passed' 'Single independent native Tab focus, matching native publication and fresh reader focus feedback; not acoustic evidence'
        }
        # Each checkpoint has a new independent event, from the exact owned PID.
        # SelectionStart/Length are native UTF-16 coordinates; nonempty ranges
        # do not assert an active endpoint when the control does not expose it.
        function Check-TextState([string]$Name,[string]$Text,[int]$Start,[int]$Length,[string]$Control='edit') {
            $script:phase=$Name
            $before=@(Read-FixtureEvents).Count
            $original=Get-LabForeground
            if ($original.pid -ne $fixtureProcess.Id -or !$original.handle) {throw 'Original text fixture foreground unavailable before checkpoint'}
            Invoke-Lab keys --allow $fixtureApp --title $title 'F8'
            Wait-Condition {
                $snapshots=@(Read-FixtureEvents | Select-Object -Skip $before | Where-Object { $_.kind -eq 'snapshot' -and $_.pid -eq $fixtureProcess.Id })
                if ($snapshots.Count -ge 1) {return $true}
                $current=Get-LabForeground
                if ($current.pid -ne $fixtureProcess.Id -or $current.handle -ne $original.handle) {
                    @{phase=$Name;expected_pid=$fixtureProcess.Id;expected_handle=$original.handle;foreground=$current} |
                        ConvertTo-Json -Compress -Depth 4 | Add-Content -Encoding utf8 (Join-Path $diag 'text-focus-refusals.jsonl')
                    throw 'Original fixture displaced before independent F8 checkpoint; no input replay'
                }
                $false
            } $Name
            $snapshots=@(Read-FixtureEvents | Select-Object -Skip $before | Where-Object { $_.kind -eq 'snapshot' -and $_.pid -eq $fixtureProcess.Id })
            if ($snapshots.Count -ne 1 -or $snapshots[0].control -cne $Control) {throw 'Checkpoint count or native focus mismatch'}
            $actual=$snapshots[0].value | ConvertFrom-Json
            if ($actual.text -cne $Text) {throw 'Exact native text mismatch'}
            if ($Start -ge 0 -and $actual.start_utf16 -ne $Start) {throw 'Native UTF-16 selection start mismatch'}
            if ($Length -ge 0 -and $actual.length_utf16 -ne $Length) {throw 'Native UTF-16 selection length mismatch'}
            if ($Start -ge 0 -and $Length -ge 0 -and $actual.selected -cne $Text.Substring($Start,$Length)) {throw 'Actual selected text mismatch'}
            Record $Name 'passed' 'Independent native control state matched' @{
                fixture_event_id=$snapshots[0].event_id; text_utf16=$Text.Length
                start_utf16=$actual.start_utf16; length_utf16=$actual.length_utf16
                active_endpoint_known=($actual.length_utf16 -eq 0)
            }
        }
        Invoke-Lab keys --allow $fixtureApp --title $title 'Ctrl+Home'
        Check-TextState 'text-review-start' $initial 0 0
        Invoke-Lab keys --allow $fixtureApp --title $title 'Ctrl+End'
        Check-TextState 'text-review-end' $initial $initial.Length 0
        Invoke-Lab keys --allow $fixtureApp --title $title 'Ctrl+A'
        Check-TextState 'text-review-unicode-select' $initial 0 $initial.Length
        Invoke-Lab keys --allow $fixtureApp --title $title 'Backspace'
        Check-TextState 'text-review-unicode-delete' '' 0 0
        Invoke-Lab keys --allow $fixtureApp --title $title 'Ctrl+Z'
        Check-TextState 'text-review-undo' $initial -1 -1
        Invoke-Lab keys --allow $fixtureApp --title $title 'Ctrl+Y'
        Check-TextState 'text-review-redo' '' 0 0
        Invoke-Lab keys --allow $fixtureApp --title $title 'Ctrl+Z' 'Ctrl+A' 'a' 'b' 'c' 'd'
        Check-TextState 'text-review-replace' 'abcd' 4 0
        Invoke-Lab keys --allow $fixtureApp --title $title 'Home' 'Right' 'Right' 'Shift+Right'
        Check-TextState 'text-review-extend' 'abcd' 2 1
        Invoke-Lab keys --allow $fixtureApp --title $title 'Shift+Left'
        Check-TextState 'text-review-reduce' 'abcd' 2 0
        Invoke-Lab keys --allow $fixtureApp --title $title 'Shift+Left'
        Check-TextState 'text-review-reverse' 'abcd' 1 1
        # Observe the content-free native sequence before opening the clipboard.
        # Polling clipboard data while the application is copying can contend
        # with its native write. Keep the exact selected-text oracle, no retry.
        Add-Type -TypeDefinition @'
using System.Runtime.InteropServices;
public static class AllAloudTextReviewClipboard {
    [DllImport("user32.dll")]
    public static extern uint GetClipboardSequenceNumber();
}
'@
        function Check-NativeClipboard([string]$Chord,[string]$NativeKey,[string]$Expected,[string]$FeedbackName,[string]$FeedbackText) {
            Set-Clipboard -Value 'synthetic clipboard canary'
            $sequence=[AllAloudTextReviewClipboard]::GetClipboardSequenceNumber()
            if (!$sequence) {throw 'Original native clipboard sequence unavailable'}
            $before=@(Read-FixtureEvents).Count
            $speechBefore=@(Read-Speech).Count
            $started=[DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
            Invoke-Lab keys --allow $fixtureApp --title $title $Chord
            Wait-Condition {
                @(Read-FixtureEvents | Select-Object -Skip $before | Where-Object {
                    $_.kind -eq 'clipboard-key-down' -and $_.pid -eq $fixtureProcess.Id -and $_.value -ceq $NativeKey
                }).Count -eq 1
            } 'independent application clipboard chord delivery' 5
            Wait-Condition { [AllAloudTextReviewClipboard]::GetClipboardSequenceNumber() -gt $sequence } 'actual clipboard sequence advance' 5
            # Observe fresh reader feedback before opening the clipboard in
            # this independent oracle, to avoid contending with its read.
            # Missing feedback is a separate failure; still check the exact
            # clipboard contents, without repeating the application action.
            $feedback=$false
            try {
                Wait-Condition {
                    @(Read-Speech | Select-Object -Skip $speechBefore | Where-Object { $_.t_ms -ge $started -and $_.text.Trim() -ceq $FeedbackText }).Count -eq 1
                } 'fresh original clipboard feedback' 5
                $feedback=$true
            } catch {}
            Wait-Condition {
                try { (Get-Clipboard -Raw -ErrorAction Stop) -ceq $Expected } catch { $false }
            } 'actual selected clipboard content' 5
            $feedback=$feedback -and (@(Read-Speech | Select-Object -Skip $speechBefore | Where-Object { $_.t_ms -ge $started -and $_.text.Trim() -ceq $FeedbackText }).Count -eq 1)
            if($feedback){Record $FeedbackName 'passed' 'Fresh reader feedback and exact independent native clipboard effect; not acoustic evidence'}
            else {Record $FeedbackName 'failed' 'Native clipboard effect occurred but expected reader feedback unavailable'}
        }
        $phase='text-review-copy'
        Check-NativeClipboard 'Ctrl+C' 'C' 'b' 'text-review-copy-feedback' 'Copied selection to clipboard'
        Check-TextState $phase 'abcd' 1 1
        $phase='text-review-cut'
        Check-NativeClipboard 'Ctrl+X' 'X' 'b' 'text-review-cut-feedback' 'cut selection to clipboard'
        Check-TextState $phase 'acd' 1 0
        Invoke-Lab keys --allow $fixtureApp --title $title 'Ctrl+V'
        Check-TextState 'text-review-paste' 'abcd' 2 0
        Set-Clipboard -Value 'synthetic clipboard cleared'
        Invoke-Lab keys --allow $fixtureApp --title $title 'Delete'
        Check-TextState 'text-review-delete-forward' 'abd' 2 0
        Invoke-Lab keys --allow $fixtureApp --title $title 'Shift+Left'
        Check-TextState 'text-review-backward-range' 'abd' 1 1
        $before=@(Read-Speech).Count
        Invoke-Lab keys --allow $fixtureApp --title $title 'Backspace'
        Check-TextState 'text-review-delete-backward' 'ad' 1 0
        $phase='text-review-deletion-feedback'
        try {
            Wait-Condition { @(Read-Speech | Select-Object -Skip $before | Where-Object { $_.text.Trim() -ceq 'b' }).Count -ge 1 } 'reader spoke removed b' 5
            Record $phase 'passed' 'Matching fresh reader speech record after independently observed deletion; not acoustic proof'
        } catch {Record $phase 'failed' 'Expected removed character feedback unavailable'; $failed=$true}
        Invoke-Lab keys --allow $fixtureApp --title $title 'Home'
        Check-TextState 'text-review-before-review' 'ad' 0 0
        $before=@(Read-Speech).Count
        Invoke-Lab keys --allow $fixtureApp --title $title 'Insert+NumpadMinus' 'Right' 'NumpadPlus'
        Check-TextState 'text-review-independent-native-state' 'ad' 0 0
        $phase='text-review-review-feedback'
        try {
            Wait-Condition { @(Read-Speech | Select-Object -Skip $before | Where-Object { $_.text.Trim() -ceq 'd' }).Count -ge 1 } 'review moved to d' 5
            Record $phase 'passed' 'Review feedback reached d while native caret stayed at start'
        } catch {Record $phase 'failed' 'Expected independent review movement feedback unavailable'; $failed=$true}
        Check-TextFocus 'text-review-readonly-focus' 'readonly' 'Synthetic readonly editor'
        $readonlyBefore=@(Read-FixtureEvents).Count
        Invoke-Lab keys --allow $fixtureApp --title $title 'a' 'Delete' 'Backspace'
        $phase='text-review-readonly'
        Wait-Condition {
            $delivered=@(Read-FixtureEvents | Select-Object -Skip $readonlyBefore | Where-Object {
                $_.pid -eq $fixtureProcess.Id -and $_.kind -eq 'ordinary-edit-key' -and $_.control -ceq 'readonly'
            } | ForEach-Object value)
            ($delivered -join ',') -ceq 'Delete,Back'
        } 'independent read-only Delete and Backspace delivery'
        Check-TextState 'text-review-readonly' 'Immutable synthetic text' -1 -1 'readonly'
        if (@(Read-FixtureEvents | Where-Object kind -eq 'unexpected-change').Count) {throw 'Read-only text was mutated'}

        # Additional ordinary Win32 Edit tests. These are distinct from the
        # existing RichEdit cases and from experimental typed C0 actions.
        # The original application action is never retried.
        function Check-OrdinaryEffect([string]$Name,[string]$Control,[string]$Chord,[string]$Delivered,[string]$Text,[int]$Caret,[string]$Feedback,[string]$RefusalKey='',[int]$SelectionLength=0) {
            $script:phase=$Name
            $eventBefore=@(Read-FixtureEvents).Count
            $speechBefore=@(Read-Speech).Count
            $debugBefore=@(Get-Content $debug).Count
            $started=[DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
            Invoke-Lab keys --allow $fixtureApp --title $title $Chord
            Wait-Condition {
                @(Read-FixtureEvents | Select-Object -Skip $eventBefore | Where-Object {
                    $_.pid -eq $fixtureProcess.Id -and $_.kind -eq 'ordinary-edit-key' -and $_.control -ceq $Control -and $_.value -ceq $Delivered
                }).Count -eq 1
            } 'independent ordinary edit chord delivery' 5
            Check-TextState "$Name-state" $Text $Caret $SelectionLength $Control
            $script:phase="$Name-feedback"
            if($RefusalKey){
                # Prove the reader processed the tagged no-effect read, not
                # simply that no speech arrived during an arbitrary timeout.
                Wait-Condition {
                    @(Get-Content $debug | Select-Object -Skip $debugBefore | Where-Object {
                        $_ -match 'ordinary-edit-effect-unobserved' -and $_ -match ('key='+[regex]::Escape($RefusalKey)+'(?:\s|$)')
                    }).Count -eq 1
                } 'content-free original effect refusal' 5
                if(@(Read-Speech | Select-Object -Skip $speechBefore | Where-Object {
                    $_.t_ms -ge $started -and $_.text.Trim() -ceq $Feedback
                }).Count){throw 'Reader claimed a refused ordinary edit'}
                Record "$Name-feedback" 'passed' 'Independent unchanged native text and original effect refusal; no matching success announcement'
            }else{
                Wait-Condition {
                    @(Read-Speech | Select-Object -Skip $speechBefore | Where-Object {
                        $_.t_ms -ge $started -and $_.text.Trim() -ceq $Feedback
                    }).Count -eq 1
                } 'fresh observed ordinary edit feedback' 5
                Record "$Name-feedback" 'passed' 'Independent exact native state and fresh matching reader feedback; not acoustic proof'
            }
        }
        Invoke-Lab keys --allow $fixtureApp --title $title 'Ctrl+Home'
        Check-TextState 'text-review-ordinary-readonly-start' 'Immutable synthetic text' 0 0 'readonly'
        Check-OrdinaryEffect 'text-review-ordinary-readonly-delete' 'readonly' 'Delete' 'Delete' 'Immutable synthetic text' 0 'I' 'DeleteForward'
        Set-Clipboard -Value 'synthetic paste canary'
        Check-OrdinaryEffect 'text-review-ordinary-readonly-paste' 'readonly' 'Ctrl+V' 'Ctrl+V' 'Immutable synthetic text' 0 'Pasted from clipboard' 'Paste'
        if((Get-Clipboard -Raw) -cne 'synthetic paste canary'){throw 'Read-only paste altered the independent clipboard sentinel'}
        if (@(Read-FixtureEvents | Where-Object kind -eq 'unexpected-change').Count) {throw 'Read-only text was mutated'}
        Check-TextFocus 'text-review-ordinary-focus' 'plain' 'Synthetic ordinary editor'
        Invoke-Lab keys --allow $fixtureApp --title $title 'End'
        $plainInitial='A😀é x'
        Check-TextState 'text-review-ordinary-start' $plainInitial $plainInitial.Length 0 'plain'
        $afterBackspace='A😀é '
        Check-OrdinaryEffect 'text-review-ordinary-backspace' 'plain' 'Backspace' 'Back' $afterBackspace $afterBackspace.Length 'x'
        # The actual restored selection is recorded, not prescribed for native undo.
        Check-OrdinaryEffect 'text-review-ordinary-undo' 'plain' 'Ctrl+Z' 'Ctrl+Z' $plainInitial -1 'Undo' '' -1
        Invoke-Lab keys --allow $fixtureApp --title $title 'End'
        Check-TextState 'text-review-ordinary-before-paste' $plainInitial $plainInitial.Length 0 'plain'
        Set-Clipboard -Value 'q'
        $afterPaste=$plainInitial+'q'
        Check-OrdinaryEffect 'text-review-ordinary-paste' 'plain' 'Ctrl+V' 'Ctrl+V' $afterPaste $afterPaste.Length 'Pasted from clipboard'
        Set-Clipboard -Value 'synthetic clipboard cleared'
    } elseif ($Suite -in @('Chess','ChessHidden')) {
        $phase='chess-fixture-ready'
        $title='AllAloud Chess CI'
        $extra = if ($Suite -eq 'ChessHidden') { @('-HideNotation') } else { @() }
        $fixtureProcess=Start-TestFixture 'chess-fixture.ps1' -Extra $extra
        Wait-Front $title
        Wait-Condition { @(Read-FixtureEvents | Where-Object { $_.kind -eq 'ready' -and $_.pid -eq $fixtureProcess.Id }).Count -eq 1 } 'board fixture ready'
        Record $phase 'passed' 'Independent synthetic board starts at e2'
        $phase='chess-board-navigation'
        Invoke-Lab keys --allow $fixtureApp --title $title 'Up' 'Down'
        Wait-Condition { (@(Read-FixtureEvents | Where-Object kind -eq 'board-cursor' | ForEach-Object value) -join ',') -ceq 'e4,e2' } 'board cursor movement without move'
        if (@(Read-FixtureEvents | Where-Object kind -eq 'move').Count) { throw 'Navigation unexpectedly moved the pawn' }
        Record $phase 'passed' 'Actual cursor changed without committing a move'
        $phase='chess-piece-selection'
        Invoke-Lab keys --allow $fixtureApp --title $title 'Space'
        Wait-Condition { @(Read-FixtureEvents | Where-Object { $_.kind -eq 'piece-selected' -and $_.value -eq 'e2' }).Count -eq 1 } 'actual selected square'
        Record $phase 'passed' 'Fixture independently selected e2'
        $phase='chess-move-delivered'
        $speechBefore=@(Read-Speech).Count
        Invoke-Lab keys --allow $fixtureApp --title $title 'Up' 'Space'
        Wait-Condition { @(Read-FixtureEvents | Where-Object { $_.kind -eq 'move' -and $_.value -eq '1:e2e4' }).Count -eq 1 } 'actual move e2e4'
        Record $phase 'passed' 'Independent fixture committed the expected move exactly once'
        $phase='chess-notification-sources'
        $expectedSources=if ($Suite -eq 'ChessHidden') {1} else {2}
        Wait-Condition { @(Read-FixtureEvents | Where-Object { $_.kind -eq 'move-notification' -and $_.value -eq '1:True' }).Count -eq $expectedSources } 'native notifications from actual move'
        Record $phase 'passed' "Fixture independently recorded $expectedSources source notification(s) for one move"
        $phase='chess-move-announcement'
        Start-Sleep -Milliseconds 1200
        $matches=@(Read-Speech | Select-Object -Skip $speechBefore | Where-Object { $_.text -match 'White\s+pawn\s+e2\s+to\s+e4' })
        if ($matches.Count -ne 1) {
            Record $phase 'failed' 'Expected one move announcement in bounded observation' @{matching_entries=$matches.Count}
            $failed=$true
        } else {Record $phase 'passed' 'One matching speech-history utterance for the fixture move; not acoustic or proof of runtime correlation'}
        $phase='chess-rewind-effect'
        Invoke-Lab keys --allow $fixtureApp --title $title 'Home'
        Wait-Condition { @(Read-FixtureEvents | Where-Object { $_.kind -eq 'rewind' -and $_.value -eq 'e2' }).Count -eq 1 } 'explicit rewind'
        Record $phase 'passed' 'Independent fixture restored e2 without creating a move'
        $phase='chess-repeat-delivered'
        $speechBefore=@(Read-Speech).Count
        Invoke-Lab keys --allow $fixtureApp --title $title 'Space' 'Up' 'Space'
        Wait-Condition { @(Read-FixtureEvents | Where-Object { $_.kind -eq 'move' -and $_.value -eq '2:e2e4' }).Count -eq 1 } 'second distinct move e2e4'
        Wait-Condition { @(Read-FixtureEvents | Where-Object { $_.kind -eq 'move-notification' -and $_.value -eq '2:True' }).Count -eq $expectedSources } 'second move native notifications'
        Record $phase 'passed' 'Independent fixture observed second distinct action with equal speech text'
        $phase='chess-repeat-announced'
        Start-Sleep -Milliseconds 1200
        $matches=@(Read-Speech | Select-Object -Skip $speechBefore | Where-Object { $_.text -match 'White\s+pawn\s+e2\s+to\s+e4' })
        if ($matches.Count -ne 1) {
            Record $phase 'failed' 'Expected exactly one fresh utterance for repeated legitimate move' @{matching_entries=$matches.Count}
            $failed=$true
        } else {Record $phase 'passed' 'Distinct repeated move announced once; not acoustic or runtime-causality proof'}
        $phase='chess-pane-navigation'
        Invoke-Lab keys --allow $fixtureApp --title $title 'Tab'
        $nextPane=if ($Suite -eq 'ChessHidden') {'explorer'} else {'notation'}
        Wait-Condition { @(Read-FixtureEvents | Where-Object { $_.kind -eq 'focus' -and $_.control -eq $nextPane }).Count -eq 1 } 'actual next pane focus'
        Record $phase 'passed' "Fixture observed focus on $nextPane"
    } elseif ($Suite -eq 'Emergency') {
        $phase='emergency-fixture-ready'
        $title='AllAloud CI Window'
        $fixtureProcess=Start-TestFixture 'desktop-fixture.ps1'
        Wait-Front $title
        Wait-Condition { @(Read-FixtureEvents | Where-Object { $_.kind -eq 'focus' -and $_.control -eq 'Alpha action' -and $_.pid -eq $fixtureProcess.Id }).Count -ge 1 } 'initial native focus'
        Record $phase 'passed' 'Independent native fixture focused'
        $phase='emergency-external-stop'
        $before=@(Read-FixtureEvents).Count
        $stopStart=[Diagnostics.Stopwatch]::GetTimestamp()
        Stop-Reader
        $stopCompleted=[Diagnostics.Stopwatch]::GetTimestamp()
        Record $phase 'passed' 'External quit completed; no injected stop chord'
        $phase='emergency-keyboard-restored'
        Invoke-Lab keys --allow $fixtureApp --title $title 'Tab'
        Wait-Condition { @(Read-FixtureEvents | Select-Object -Skip $before | Where-Object { $_.kind -eq 'focus' -and $_.control -eq 'Beta action' -and $_.pid -eq $fixtureProcess.Id }).Count -eq 1 } 'ordinary input after stop'
        $effect=@(Read-FixtureEvents | Select-Object -Skip $before | Where-Object { $_.kind -eq 'focus' -and $_.control -eq 'Beta action' })[0]
        $elapsed=1000.0*([long]$effect.qpc_ticks-$stopStart)/[Diagnostics.Stopwatch]::Frequency
        Record $phase 'passed' 'Fixture independently observed ordinary Tab after external stop; not a hung-engine scenario' @{stop_to_observed_focus_ms=$elapsed;includes_process_launch=$true;stop_start_ticks=$stopStart;stop_completed_ticks=$stopCompleted;fixture_event_id=$effect.event_id}
    } elseif ($Suite -eq 'Console') {
        $phase='console-fixture-ready'
        $title='AllAloud Synthetic Console CI'
        $consolePath=Join-Path $root 'tests/windows/console-fixture.ps1'
        # Start a separate interactive console, not redirected stdin or simulated shell output.
        $fixtureProcess=Start-Process $fixtureShell -ArgumentList @('-NoProfile','-File',('"' + $consolePath + '"'),'-Journal',('"' + $journal + '"')) -PassThru
        [void](Write-LabProcessArchitecture 'fixture-console' $fixtureProcess.Id (Join-Path $diag 'process-architecture.jsonl'))
        try {
            Wait-Front $title
            Wait-Condition { @(Read-FixtureEvents | Where-Object { $_.kind -eq 'ready' -and $_.pid -eq $fixtureProcess.Id }).Count -eq 1 } 'console fixture ready'
        } catch {
            Record $phase 'blocked' 'Interactive console fixture not available in intended foreground'
            throw 'Console readiness blocked'
        }
        Record $phase 'passed' 'Owned synthetic console signaled readiness'
        $phase='console-input-delivered'
        for ($i=1; $i -le 2; $i++) {
            $current=Get-LabForeground
            if ($current.title -ne $title -or $current.process -notin @('WindowsTerminal','pwsh','conhost','OpenConsole')) { throw 'Console foreground identity mismatch' }
            if ($i -eq 1) {
                Invoke-Lab keys --allow 'WindowsTerminal,pwsh,conhost,OpenConsole' --title $title 'a' 'b' 'c' 'Enter'
            } else {
                # Cooked console input must retain caret ownership and insert b between a and c.
                Invoke-Lab keys --allow 'WindowsTerminal,pwsh,conhost,OpenConsole' --title $title 'a' 'c' 'Left' 'b' 'Enter'
            }
            Wait-Condition { @(Read-FixtureEvents | Where-Object { $_.kind -eq 'input-match' -and $_.value -eq "${i}:True" }).Count -eq 1 } 'actual line read by console fixture'
        }
        Record $phase 'passed' 'Independent console read both exact synthetic input lines, including a caret edit'
        $phase='console-independent-output'
        Wait-Condition { @(Read-FixtureEvents | Where-Object kind -eq 'independent-output').Count -eq 2 } 'two independent application output records'
        Record $phase 'passed' 'Independent application emitted equal output for distinct input events'
        $phase='console-burst-effect'
        Wait-Condition {
            (@(Read-FixtureEvents | Where-Object kind -eq 'burst-output' | ForEach-Object value) -join ',') -ceq ((1..32) -join ',')
        } '32 ordered independent terminal emissions'
        Wait-Condition { @(Read-FixtureEvents | Where-Object { $_.kind -eq 'prompt-output' -and $_.value -ceq 'Synthetic final prompt>' }).Count -eq 1 } 'final prompt emission'
        Record $phase 'passed' 'Independent console journal recorded every burst emission and final prompt; not speech coverage'
        Record 'console-provenance' 'not-run' 'Reader-owned diagnostics versus independent output requires C1 provenance instrumentation'
        # Capture observed matching log count, not an inference about output provenance.
        Record 'console-log-observation' 'info' 'Matching synthetic output in speech history (not proof of causal provenance)' @{matching_entries=@(Read-Speech | Where-Object text -match 'Synthetic console update').Count}
    } elseif ($Suite -eq 'Protected') {
        $phase = 'protected-fixture-ready'
        $title = 'AllAloud Protected CI'
        $fixtureProcess = Start-TestFixture 'protected-fixture.ps1'
        Wait-Front $title
        Wait-Condition { @(Read-FixtureEvents | Where-Object kind -eq 'ready').Count -eq 1 } 'independent fixture ready'
        [void](Write-LabProcessArchitecture 'protected-fixture' $fixtureProcess.Id (Join-Path $diag 'process-architecture.jsonl'))
        Record $phase 'passed' 'Synthetic fixture journal ready'
        $phase = 'protected-ordinary-before'
        Invoke-Lab keys --allow $fixtureApp --title $title 'a' 'b' 'c'
        Wait-Condition { @(Read-FixtureEvents | Where-Object kind -eq 'ordinary-match').Count -eq 1 } 'exact ordinary text state'
        Record $phase 'passed' 'Fixture confirmed ordinary text'
        $phase = 'protected-focus'
        Invoke-Lab keys --allow $fixtureApp --title $title 'Tab'
        Wait-Condition { @(Read-FixtureEvents | Where-Object { $_.kind -eq 'focus' -and $_.control -eq 'protected' }).Count -eq 1 } 'independent protected focus'
        Record $phase 'passed' 'Fixture confirmed protected focus'
        $phase = 'protected-input-delivered'
        # Do not route protected input through generic command transcripts.
        # Only this fixed synthetic fixture may receive this sequence.
        $before = @(Read-Speech).Count
        $guard = Get-LabForeground
        if ($guard.pid -ne $fixtureProcess.Id -or $guard.title -ne $title) { throw 'Protected fixture foreground mismatch' }
        & $lab keys --allow $fixtureApp --title $title 'q' 'x' '9' 'v' 'z' '7' 'k' 'm' *> $null
        if ($LASTEXITCODE -ne 0) { throw 'Protected synthetic input injection refused' }
        Wait-Condition { @(Read-FixtureEvents | Where-Object kind -eq 'protected-match').Count -eq 1 } 'exact protected state without text capture'
        Record $phase 'passed' 'Fixture local equality oracle verified protected input'
        $phase = 'protected-speech-redaction'
        # Bounded observation, not proof against arbitrarily delayed leakage.
        Start-Sleep -Milliseconds 1200
        $fresh = @(Read-Speech | Select-Object -Skip $before)
        $combined = ($fresh | ForEach-Object text) -join ''
        $literal = 'qx9vz7km'
        $single = @($fresh | Where-Object { $_.text.Trim() -match '^[qx9vz7km]$' })
        if ($combined -match $literal -or $single.Count -gt 0) {
            Record $phase 'failed' 'Synthetic protected canary leaked into speech history'
            $failed = $true
        } else { Record $phase 'passed' 'No contiguous or individual synthetic canary speech in bounded observation' }
        $phase = 'protected-ordinary-after'
        Invoke-Lab keys --allow $fixtureApp --title $title 'Shift+Tab' 'End' 'd' 'e'
        Wait-Condition { @(Read-FixtureEvents | Where-Object kind -eq 'ordinary-after-match').Count -eq 1 } 'ordinary text after protected transition'
        Record $phase 'passed' 'Fixture verified ordinary editing resumed'
    } elseif ($Suite -in @('Advanced','Recovery')) {
        $phase = 'fixture-startup'
        $fixtureName = if ($Suite -eq 'Advanced') { 'advanced-fixture.ps1' } else { 'desktop-fixture.ps1' }
        $title = if ($Suite -eq 'Advanced') { 'AllAloud Advanced CI' } else { 'AllAloud CI Window' }
        $fixturePath = Join-Path $root "tests/windows/$fixtureName"
        $shell = $fixtureShell
        $fixtureProcess = Start-TestFixture $fixtureName
        Wait-Front $title
        Record 'fixture-startup' 'passed' "PID=$($fixtureProcess.Id)"
        Start-Sleep -Seconds 1
        if ($Suite -eq 'Advanced') {
            $groups = @(
                {
                    Invoke-Lab keys --allow $fixtureApp --title $title 'F2'
                    Assert-Announcement 'native-text-focus' 'Sapphire\s+editor|Xq\s+Bravo\s+Cedar' { Invoke-Lab keys --allow $fixtureApp --title $title 'Insert+Tab' }
                    Invoke-Lab keys --allow $fixtureApp --title $title 'Home'
                    Assert-Announcement 'native-character' '\bq\b' { Invoke-Lab keys --allow $fixtureApp --title $title 'Right' }
                    Assert-Announcement 'native-word' '\bBravo\b' { Invoke-Lab keys --allow $fixtureApp --title $title 'Ctrl+Right' }
                    Invoke-Lab keys --allow $fixtureApp --title $title 'Home' 'Ctrl+Right' 'Ctrl+Shift+Right'
                    Assert-Announcement 'native-selection' '\bBravo\b' { Invoke-Lab keys --allow $fixtureApp --title $title 'Insert+Shift+Down' }
                },
                {
                    Invoke-Lab keys --allow $fixtureApp --title $title 'F2' 'End'
                    $script:phase = 'typing-echo'
                    $debugBefore = @(Get-Content $debug).Count
                    $eventBefore = @(Read-FixtureEvents).Count
                    Invoke-Lab keys --allow $fixtureApp --title $title 'z'
                    Wait-Condition { ((Get-Content $debug | Select-Object -Skip $debugBefore) -join ' ') -match 'typing echo chars=1(?:\s|$)' } 'typing echo dispatch'
                    Wait-Condition { @(Read-FixtureEvents | Select-Object -Skip $eventBefore | Where-Object { $_.kind -eq 'text' -and $_.value -eq 'Xq Bravo Cedarz' }).Count -gt 0 } 'typed character delivered to native field'
                    Record 'typing-echo' 'passed' 'Content-free one-character echo dispatch and exact independent native text mutation; not proof of the echoed character or audible synthesis'
                },
                {
                    Invoke-Lab keys --allow $fixtureApp --title $title 'F3'
                    Assert-Announcement 'native-multiline-focus' 'Lapis\s+multiline|First synthetic sentence' { Invoke-Lab keys --allow $fixtureApp --title $title 'Insert+Tab' }
                    Invoke-Lab keys --allow $fixtureApp --title $title 'Ctrl+Home'
                    Assert-Announcement 'native-line' 'Second synthetic sentence' { Invoke-Lab keys --allow $fixtureApp --title $title 'Down' }
                },
                {
                    Invoke-Lab keys --allow $fixtureApp --title $title 'F5'
                    Assert-Announcement 'native-list-focus' 'Planet\s+list|Mercury\s+item' { Invoke-Lab keys --allow $fixtureApp --title $title 'Insert+Tab' }
                    Assert-Announcement 'native-list-next' 'Venus\s+item' { Invoke-Lab keys --allow $fixtureApp --title $title 'Down' }
                },
                {
                    Invoke-Lab keys --allow $fixtureApp --title $title 'F6'
                    Assert-Announcement 'native-tree-focus' 'Planet\s+tree|Saturn\s+root' { Invoke-Lab keys --allow $fixtureApp --title $title 'Insert+Tab' }
                    Invoke-Lab keys --allow $fixtureApp --title $title 'Right'
                    try { Assert-Announcement 'native-tree-child' 'Titan\s+child' { Invoke-Lab keys --allow $fixtureApp --title $title 'Down' } }
                    catch {
                        Record 'native-tree-child' 'failed' $_.Exception.Message; $script:failed = $true
                        & $lab focus 2>&1 | Out-File (Join-Path $diag 'tree-focus-after-selection.json')
                        & $lab snapshot --api uia --out (Join-Path $diag 'tree-native-window.uia.json') 2>&1 | Out-File (Join-Path $diag 'tree-snapshot-probe.txt')
                    }
                    $script:phase = 'native-tree-child-delivered'
                    Wait-Condition { @(Read-FixtureEvents | Where-Object { $_.kind -eq 'tree-selection' -and $_.value -eq 'Titan child' }).Count -gt 0 } 'native tree selected child'
                    Record 'native-tree-child-delivered' 'passed' 'TreeView independently reports selected child'
                },
                {
                    Invoke-Lab keys --allow $fixtureApp --title $title 'F7'
                    Assert-Announcement 'native-grid-focus' 'Planet\s+grid|Neptune' { Invoke-Lab keys --allow $fixtureApp --title $title 'Insert+Tab' }
                    Assert-Announcement 'native-grid-cell' '\b16\b' { Invoke-Lab keys --allow $fixtureApp --title $title 'Right' }
                },
                {
                    Invoke-Lab keys --allow $fixtureApp --title $title 'F2'
                    Assert-Announcement 'native-menu' 'Open\s+synthetic' { Invoke-Lab keys --allow $fixtureApp --title $title 'Alt+F' }
                    Assert-Announcement 'native-menu-nested' 'Nested' { Invoke-Lab keys --allow $fixtureApp --title $title 'Down' }
                    Assert-Announcement 'native-menu-leaf' 'Leaf\s+command' { Invoke-Lab keys --allow $fixtureApp --title $title 'Right' }
                    Invoke-Lab keys --allow $fixtureApp --title $title 'Escape' 'Escape'
                }
            )
            $groupIndex=0
            foreach ($group in $groups) {
                $groupIndex++
                $phase = ('advanced-group-setup-{0:D2}' -f $groupIndex)
                try { & $group } catch {
                    if (@($results | Where-Object { $_.name -eq $phase -and $_.status -ne 'info' }).Count) {
                        Record ('advanced-group-followup-{0:D2}' -f $groupIndex) 'failed' $_.Exception.Message
                    } else {Record $phase 'failed' $_.Exception.Message}
                    $failed = $true
                }
            }
        } else {
            Assert-Announcement 'recovery-initial-tab' 'Beta\s+action' { Invoke-Lab keys --allow $fixtureApp --title $title 'Tab' }
            Assert-Announcement 'recovery-initial-backtab' 'Alpha\s+action' { Invoke-Lab keys --allow $fixtureApp --title $title 'Shift+Tab' }
            Assert-Announcement 'recovery-initial-focus' 'Alpha\s+action' { Invoke-Lab keys --allow $fixtureApp --title $title 'Insert+Tab' }
            $phase = 'fixture-close'
            Invoke-Lab keys --allow $fixtureApp --title $title 'Alt+F4'
            Wait-Condition { $fixtureProcess.Refresh(); $fixtureProcess.HasExited } 'fixture process closed'
            Record 'fixture-close' 'passed' 'Synthetic application closed without stopping reader'
            $phase = 'fixture-restart'
            $fixtureProcess = Start-TestFixture $fixtureName 'fixture-restart'
            Wait-Front $title
            Record 'fixture-restart' 'passed' "PID=$($fixtureProcess.Id)"
            Assert-Announcement 'recovery-focus' 'Alpha\s+action' { Invoke-Lab keys --allow $fixtureApp --title $title 'Insert+Tab' }
            Assert-Announcement 'recovery-navigation' 'Beta\s+action' { Invoke-Lab keys --allow $fixtureApp --title $title 'Tab' }
            $phase = 'recovery-native-effect'
            Wait-Condition { @(Read-FixtureEvents | Where-Object { $_.kind -eq 'focus' -and $_.control -eq 'Beta action' -and $_.pid -eq $fixtureProcess.Id }).Count -ge 1 } 'replacement fixture actual native focus'
            Record $phase 'passed' 'Independent replacement process journal confirms delivered native navigation'

        }
    } elseif ($Suite -in @('Profiles','OwnUi','Notification','Switch','Crash')) {
        $phase = 'fixture-startup'
        $title = if ($Suite -eq 'Notification') { 'AllAloud Notification CI' } else { 'AllAloud CI Window' }
        $fixtureName = if ($Suite -eq 'Notification') { 'notification-fixture.ps1' } else { 'desktop-fixture.ps1' }
        $fixtureProcess = Start-TestFixture $fixtureName
        Wait-Front $title
        Record 'fixture-startup' 'passed' "PID=$($fixtureProcess.Id)"
        Start-Sleep -Seconds 1
        switch ($Suite) {
            'Profiles' {
                Assert-Announcement 'profile-initial-tab' 'Beta\s+action' { Invoke-Lab keys --allow $fixtureApp --title $title 'Tab' }
                Assert-Announcement 'profile-initial-backtab' 'Alpha\s+action' { Invoke-Lab keys --allow $fixtureApp --title $title 'Shift+Tab' }
                Assert-Announcement 'laptop-title' 'AllAloud\s+CI\s+Window' { Invoke-Lab keys --allow $fixtureApp --title $title 'CapsLock+T' }
                Assert-Announcement 'laptop-insert-compatible' 'AllAloud\s+CI\s+Window' { Invoke-Lab keys --allow $fixtureApp --title $title 'Insert+T' }
                Assert-Announcement 'laptop-focus' 'Alpha\s+action' { Invoke-Lab keys --allow $fixtureApp --title $title 'CapsLock+Tab' }
                Assert-Announcement 'typing-profile-cycle' '\bWords\b' { Invoke-Lab keys --allow $fixtureApp --title $title 'CapsLock+2' }
            }
            'OwnUi' {
                foreach ($case in @(
                    @('settings-center','Insert+6','Okur Settings Center'),
                    @('quick-settings','Insert+V','QuickSettings'),
                    @('voice-profile-dialog','Insert+Ctrl+S','Select a Voice Profile')
                )) {
                    $phase = $case[0]
                    try {
                        Invoke-Lab front $title
                        Invoke-Lab keys --allow $fixtureApp --title $title $case[1]
                        Wait-Front $case[2]
                        Assert-Announcement $case[0] ([regex]::Escape($case[2])) { Invoke-Lab keys --allow okur-ui --title $case[2] 'Insert+T' }
                        $phase = "$($case[0])-keyboard"
                        $focusBefore = (& $lab focus | Out-String).Trim()
                        if ($LASTEXITCODE -ne 0 -or !$focusBefore) { throw 'Cannot inspect initial dialog focus' }
                        Invoke-Lab keys --allow okur-ui --title $case[2] 'Tab'
                        Wait-Condition { ((& $lab focus | Out-String).Trim()) -ne $focusBefore } 'dialog Tab changes accessibility focus'
                        $focus = (& $lab focus | Out-String).Trim()
                        @{before=$focusBefore;after=$focus} | ConvertTo-Json | Out-File (Join-Path $diag "$($case[0])-focus.json")
                        if ($LASTEXITCODE -ne 0 -or !$focus) { throw 'Cannot inspect changed UI focus' }
                        Invoke-Lab keys --allow okur-ui --title $case[2] 'Escape'
                        Wait-Condition {
                            $probe = & $lab front $case[2] 2>&1
                            $LASTEXITCODE -ne 0 -and ($probe -join ' ') -match 'no visible window'
                        } 'dialog no longer discoverable after Escape'
                        Wait-Front $title
                        Record "$($case[0])-keyboard" 'passed' 'Native accessibility focus changed and dialog closed'
                    } catch { Record $phase 'failed' $_.Exception.Message; $failed = $true }
                }
            }
            'Notification' {
                Assert-Announcement 'notification-button' 'Send\s+synthetic\s+update' { Invoke-Lab keys --allow $fixtureApp --title $title 'Insert+Tab' }
                Assert-Announcement 'uia-notification' 'Synthetic\s+upload\s+completed' { Invoke-Lab keys --allow $fixtureApp --title $title 'Space' }
                $phase = 'uia-notification-delivered'
                Wait-Condition { @(Read-FixtureEvents | Where-Object { $_.kind -eq 'notification' -and $_.value -eq 'True' }).Count -gt 0 } 'fixture successfully raised UIA notification'
                Record 'uia-notification-delivered' 'passed' 'Independent native notification result'
                $phase='notification-first-count'
                Start-Sleep -Milliseconds 600
                $firstMatches=@(Read-Speech | Where-Object text -match 'Synthetic\s+upload\s+completed')
                if ($firstMatches.Count -ne 1) { throw 'Expected exactly one first notification in speech history' }
                Record $phase 'passed' 'One first notification observed'
                $before=@(Read-Speech).Count
                $phase='notification-independent-repeat'
                Invoke-Lab keys --allow $fixtureApp --title $title 'Space'
                Wait-Condition { @(Read-FixtureEvents | Where-Object { $_.kind -eq 'notification' -and $_.value -eq 'True' }).Count -eq 2 } 'second independent notification result'
                Record $phase 'passed' 'Two distinct native notification calls delivered by two actual button clicks'
                $phase='notification-repeat-announced'
                Wait-Condition { @(Read-Speech | Select-Object -Skip $before | Where-Object text -match 'Synthetic\s+upload\s+completed').Count -ge 1 } 'second independent equal-text announcement'
                Start-Sleep -Milliseconds 600
                $secondMatches=@(Read-Speech | Select-Object -Skip $before | Where-Object text -match 'Synthetic\s+upload\s+completed')
                if ($secondMatches.Count -ne 1) { throw 'Expected exactly one second equal-text notification' }
                Record $phase 'passed' 'Distinct equal text preserved in speech history; bounded observation only'
            }
            'Switch' {
                $phase = 'second-fixture-startup'
                $secondFixture = Start-TestFixture 'desktop-fixture.ps1' 'second-fixture' 'AllAloud Second CI'
                Wait-Front 'AllAloud Second CI'
                Record 'second-fixture-startup' 'passed' "PID=$($secondFixture.Id)"
                Invoke-Lab front $title
                Invoke-Lab front 'AllAloud Second CI'
                Assert-Announcement 'app-switch-first' 'AllAloud\s+CI\s+Window' { Invoke-Lab keys --allow $fixtureApp --title 'AllAloud Second CI' 'Alt+Tab' }
                $phase = 'app-switch-first-delivered'
                if ((Get-LabForeground).title -ne $title) { throw 'Alt+Tab did not switch to first fixture' }
                Record 'app-switch-first-delivered' 'passed' 'Win32 foreground agrees'
                Assert-Announcement 'app-switch-second' 'AllAloud\s+Second\s+CI' { Invoke-Lab keys --allow $fixtureApp --title $title 'Alt+Tab' }
                $phase = 'app-switch-second-delivered'
                if ((Get-LabForeground).title -ne 'AllAloud Second CI') { throw 'Alt+Tab did not switch to second fixture' }
                Record 'app-switch-second-delivered' 'passed' 'Win32 foreground agrees'
            }
            'Crash' {
                Assert-Announcement 'pre-crash-focus' 'Alpha\s+action' { Invoke-Lab keys --allow $fixtureApp --title $title 'Insert+Tab' }
                $phase = 'forced-reader-crash'
                Stop-Process -Id $readerProcess.Id -Force
                Wait-Condition { $readerProcess.Refresh(); $readerProcess.HasExited } 'forced reader exit'
                Record 'forced-reader-crash' 'passed' 'Disposable reader process deliberately terminated'
                $phase = 'crash-keyboard-pass-through'
                $before = @(Read-FixtureEvents).Count
                Invoke-Lab keys --allow $fixtureApp --title $title 'Tab'
                Wait-Condition { @(Read-FixtureEvents | Select-Object -Skip $before | Where-Object { $_.kind -eq 'focus' -and $_.control -eq 'Beta action' }).Count -eq 1 } 'native keyboard works after crash'
                Record 'crash-keyboard-pass-through' 'passed' 'Fixture independently recorded Tab focus with no reader'
                $script:log = Join-Path $diag 'speech-restart.jsonl'
                $script:debug = Join-Path $diag 'reader-restart-debug.txt'
                $readerProcess = $null
                Start-LabReader 'desktop' 'reader-restart'
                $phase = 'restart-foreground'
                Wait-Front $title
                Record 'restart-foreground' 'passed' 'Reacquired fixture after starting replacement console reader'
                Assert-Announcement 'restart-focus' 'Beta\s+action' { Invoke-Lab keys --allow $fixtureApp --title $title 'Insert+Tab' }
            }
        }
    } elseif ($Suite -in @('Electron','Tauri')) {
        $phase = 'framework-startup'
        if (!$FixtureExecutable -or !(Test-Path $FixtureExecutable)) { throw 'Native framework fixture executable missing' }
        $fixtureExe = (Resolve-Path $FixtureExecutable).Path
        $title = "AllAloud $Suite CI"
        $appName = [IO.Path]::GetFileNameWithoutExtension($fixtureExe)
        $fixtureArgs = if ($Suite -eq 'Electron') { @('--force-renderer-accessibility',('"' + (Join-Path $root 'tests/windows/electron-fixture') + '"')) } else { @() }
        $startParams = @{FilePath=$fixtureExe;PassThru=$true;RedirectStandardOutput=(Join-Path $diag 'framework-stdout.txt');RedirectStandardError=(Join-Path $diag 'framework-stderr.txt')}
        if ($fixtureArgs.Count -gt 0) { $startParams.ArgumentList=$fixtureArgs }
        $applicationProcess = Start-Process @startParams
        Wait-Front $title
        Record 'framework-startup' 'passed' "PID=$($applicationProcess.Id)"
        $phase = 'framework-page-ready'
        Wait-LabPage $title $appName 'Page has.*2\s*headings'
        Record 'framework-page-ready' 'passed' 'Virtual buffer published for intended framework window'
        Assert-Announcement 'framework-title' ([regex]::Escape($title)) { Invoke-Lab keys --allow $appName --title $title 'Insert+T' }
        foreach ($case in @(
            @('framework-heading','Application\s+heading','h'),
            @('framework-link','Application\s+link','u'),
            @('framework-button','Application\s+action','b')
        )) {
            $phase=$case[0]
            try {
                Invoke-Lab keys --allow $appName --title $title 'Ctrl+Home'
                Assert-Announcement $case[0] $case[1] { Invoke-Lab keys --allow $appName --title $title $case[2] }
            } catch { Record $phase 'failed' $_.Exception.Message; $failed=$true }
        }
        $phase='framework-activation'
        Invoke-Lab keys --allow $appName --title $title 'Ctrl+Home' 'b'
        try {
            Assert-Announcement 'framework-activation' 'Application\s+update\s+complete' { Invoke-Lab keys --allow $appName --title $title 'Enter' }
        } catch {
            Record 'framework-activation' 'failed' $_.Exception.Message
            $failed = $true
        }
        # Independently verify the actual DOM action even if the speech assertion failed.
        # Never substitute a second activation or simulated announcement.
        $phase='framework-action-delivered'
        Wait-Front "$title updated"
        if ($Suite -eq 'Tauri') {
            Wait-Condition {
                (Get-Content -Raw (Join-Path $diag 'framework-stderr.txt')) -match 'fixture-dom-action-delivered'
            } 'Tauri document-title callback confirmed DOM action'
        }
        Record 'framework-action-delivered' 'passed' 'Actual DOM handler updated native window title'
        if ($Suite -eq 'Tauri') {
            $phase='framework-updated-uia'
            $snapshot=Join-Path $diag 'framework-after-action.uia.json'
            Invoke-Lab snapshot --api uia --out $snapshot
            if ((Get-Content -Raw $snapshot) -notmatch 'Application update complete') { throw 'Updated WebView2 UIA text not observed' }
            Record 'framework-updated-uia' 'passed' 'Native UIA snapshot independently exposes updated status text'
        }
        Invoke-Lab keys --allow $appName --title $title 'Alt+F4'
    } elseif ($Suite -eq 'Settings') {
        $phase = 'settings-startup'
        Start-Process 'ms-settings:'
        Wait-Front 'Settings'
        Record 'settings-startup' 'passed' 'Settings foreground acquired'
        Assert-Announcement 'windows-settings-title' '\bSettings\b' { Invoke-Lab keys --allow 'SystemSettings,ApplicationFrameHost' --title 'Settings' 'Insert+T' }
        $phase = 'windows-settings-focus'
        # Settings navigation labels vary by image and account state. Derive the
        # oracle from an independent native UIA observation, not reader speech.
        $settingsWindow = Get-LabForeground
        $readSettingsFocus = {
            param([string]$suffix)
            $front = Get-LabForeground
            if ($front.handle -ne $settingsWindow.handle -or $front.pid -ne $settingsWindow.pid) { throw 'Settings foreground changed before UIA probe' }
            $out = Join-Path $diag "settings-focus-$suffix.json"
            $probe = Invoke-LabProbe @('focus') $out (Join-Path $diag "settings-focus-$suffix-stderr.txt") 3000
            if ($probe.timed_out -or $probe.exit_code -ne 0) { throw 'Settings independent UIA focus probe failed' }
            $front = Get-LabForeground
            if ($front.handle -ne $settingsWindow.handle -or $front.pid -ne $settingsWindow.pid) { throw 'Settings foreground changed during UIA probe' }
            Get-Content -Raw $out | ConvertFrom-Json
        }
        $beforeFocus = & $readSettingsFocus 'before'
        if ($null -eq $beforeFocus.control_type) { throw 'Settings initial UIA focus unavailable' }
        Invoke-Lab keys --allow 'SystemSettings,ApplicationFrameHost' --title 'Settings' 'Tab'
        Wait-Condition {
            $f = & $readSettingsFocus 'after'
            $null -ne $f.control_type -and -not [string]::IsNullOrWhiteSpace($f.name) -and
                ($f.name -cne $beforeFocus.name -or $f.control_type -ne $beforeFocus.control_type -or $f.class_name -cne $beforeFocus.class_name)
        } 'Windows Settings Tab changes independently observed named UIA focus'
        $afterFocus = Get-Content -Raw (Join-Path $diag 'settings-focus-after.json') | ConvertFrom-Json
        Assert-Announcement 'windows-settings-focus' ([regex]::Escape($afterFocus.name)) { Invoke-Lab keys --allow 'SystemSettings,ApplicationFrameHost' --title 'Settings' 'Insert+Tab' }
        $phase = 'windows-settings-focus-stability'
        $finalFocus = & $readSettingsFocus 'confirmed'
        if ($finalFocus.name -cne $afterFocus.name -or $finalFocus.control_type -ne $afterFocus.control_type -or $finalFocus.class_name -cne $afterFocus.class_name) { throw 'Settings focus changed during reader focus command' }
        Record $phase 'passed' 'Independent UIA confirms stable named focus before and after reader command'
        Invoke-Lab keys --allow 'SystemSettings,ApplicationFrameHost' --title 'Settings' 'Alt+F4'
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
        if ($Suite -eq 'Explorer') {
            try {
                Assert-Announcement 'explorer-initial-focus' 'AllAloudSyntheticDocument' { Invoke-Lab keys --allow $appName --title $title 'Down' }
            } catch { Record 'explorer-initial-focus' 'failed' $_.Exception.Message; $failed = $true }
        }
        try { Assert-Announcement 'application-title' $title { Invoke-Lab keys --allow $appName --title $title 'Insert+T' } }
        catch { Record 'application-title' 'failed' $_.Exception.Message; $failed = $true }
        if ($Suite -eq 'Notepad') {
            Invoke-Lab keys --allow $appName --title $title 'Ctrl+Home'
            Assert-Announcement 'notepad-line' 'Second synthetic sentence' { Invoke-Lab keys --allow $appName --title $title 'Down' }
            $phase = 'notepad-save-effect'
            $sentinel = Join-Path $testFolder 'AllAloudUntouched.txt'
            [IO.File]::WriteAllText($sentinel,'Unchanged synthetic sentinel.')
            $before = [IO.File]::ReadAllText($file)
            Invoke-Lab keys --allow $appName --title $title 'Ctrl+End' 'a' 'b' 'c' 'Ctrl+S'
            Wait-Condition { [IO.File]::ReadAllText($file).Replace("`r`n","`n") -ceq ($before.Replace("`r`n","`n") + 'abc') } 'exact Notepad saved document'
            if ([IO.File]::ReadAllText($sentinel) -cne 'Unchanged synthetic sentinel.') { throw 'Unrelated file changed' }
            Record $phase 'passed' 'Independent disk read verified exact appended text and untouched sibling'
            $phase = 'notepad-save-dialog-cancel'
            $savedBytes = [Convert]::ToBase64String([IO.File]::ReadAllBytes($file))
            $beforeNames = @(Get-ChildItem -LiteralPath $testFolder -File | Sort-Object Name | ForEach-Object Name) -join '|'
            $editorFront = Get-LabForeground
            Invoke-Lab keys --allow $appName --title $title 'Ctrl+Shift+S'
            try {
                Wait-Condition {
                    $f = Get-LabForeground
                    $f.process -eq $appName -and $f.pid -eq $editorFront.pid -and $f.handle -ne $editorFront.handle -and $f.title -eq 'Save As'
                } 'owned Notepad Save As dialog'
            } catch {
                Record $phase 'blocked' 'Expected English Save As modal not independently identified; no modal input sent'
                throw
            }
            Invoke-Lab keys --allow $appName --title 'Save As' 'Escape'
            Wait-Condition {
                $f = Get-LabForeground
                $f.pid -eq $editorFront.pid -and $f.handle -eq $editorFront.handle
            } 'original Notepad window restored after cancel'
            if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($file)) -cne $savedBytes) {throw 'Cancel changed saved file'}
            if ((@(Get-ChildItem -LiteralPath $testFolder -File | Sort-Object Name | ForEach-Object Name) -join '|') -cne $beforeNames) {throw 'Cancel changed file inventory'}
            Record $phase 'passed' 'Owned native Save As dialog cancelled, original window restored, exact file and inventory unchanged'
        } else {
            Invoke-Lab keys --allow $appName --title $title 'Down'
            Assert-Announcement 'explorer-selection' 'AllAloudSyntheticDocument' { Invoke-Lab keys --allow $appName --title $title 'Insert+Tab' }
            $phase = 'explorer-rename-effect'
            $sentinel = Join-Path $testFolder 'AllAloudUntouched.txt'
            [IO.File]::WriteAllText($sentinel,'Unchanged synthetic sentinel.')
            $original = [Convert]::ToBase64String([IO.File]::ReadAllBytes($file))
            $renamed = Join-Path $testFolder 'gamma.txt'
            # F2 in Explorer selects the basename, preserving the extension.
            # Foreground identity is enforced by the existing lab input helper.
            Invoke-Lab keys --allow $appName --title $title 'F2' 'g' 'a' 'm' 'm' 'a' 'Enter'
            Wait-Condition { (Test-Path -LiteralPath $renamed) -and !(Test-Path -LiteralPath $file) } 'exact Explorer rename effect'
            if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($renamed)) -cne $original) { throw 'Renamed file bytes changed' }
            if ([IO.File]::ReadAllText($sentinel) -cne 'Unchanged synthetic sentinel.') { throw 'Unrelated file changed' }
            Record $phase 'passed' 'Independent disk read verified renamed file identity, bytes and untouched sibling'
        }
        $phase = 'application-close'
        Invoke-Lab keys --allow $appName --title $title 'Alt+F4'
        Record 'application-close' 'info' 'Close key sent to synthetic window; process exit not asserted'
    } else {
        $phase = 'browser-startup'
        $chrome = @("$env:ProgramFiles\Google\Chrome\Application\chrome.exe","${env:ProgramFiles(x86)}\Google\Chrome\Application\chrome.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
        $edge = @("$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe","${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
        $browser = if ($Suite -in @('Chrome','ChromeModes','ChromeLandmarks','ChromeAddress','LargeDocument')) { $chrome } else { $edge }
        if (!$browser) { throw "Required browser $Suite not installed" }
        $html = Join-Path $diag 'web-fixture.html'
        '<!doctype html><html lang="en"><title>AllAloud Web CI</title><h1>Orchard heading</h1><p>Test page</p><a href="#end" onclick="document.title=&quot;AllAloud Web CI linked meadow&quot;">Silver link</a><h2 id="end">Meadow heading</h2><button type="button" onclick="document.title=&quot;AllAloud Web CI submitted &quot;+document.getElementById(&quot;workflow-code&quot;).value+&quot; &quot;+document.getElementById(&quot;workflow-confirm&quot;).checked">Amber button</button><section role="region" aria-label="Cedar landmark"><p>Region content</p></section><nav aria-label="Juniper navigation"><a href="#end">Go to meadow</a></nav><main><table><caption>Quartz table</caption><tr><th>Fruit</th><th>Count</th></tr><tr><td>Pear</td><td>3</td></tr></table><ul><li>Juniper item</li><li>Maple item</li></ul><label>Indigo field<input id="workflow-code" type="text" oninput="document.title=&quot;AllAloud Web CI typed &quot;+this.value;document.getElementById(&quot;status&quot;).textContent=&quot;Cobalt update &quot;+this.value"></label><div id="status" role="status" aria-live="polite"></div><label><input id="workflow-confirm" type="checkbox" onchange="document.title=&quot;AllAloud Web CI checked &quot;+this.checked">Ruby checkbox</label></main></html>' | Set-Content -Encoding utf8 $html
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
        $front = Get-LabForeground
        [void](Write-LabProcessArchitecture 'browser-foreground' $front.pid (Join-Path $diag 'process-architecture.jsonl'))
        # Page readiness is observed before IA2 capture and input, not inferred from a sleep.
        $phase = 'web-page-ready'
        $expectedHeadings = if ($Suite -eq 'LargeDocument') { 'Page has\s+2\s*headings' } else { 'Page has.*2\s*headings' }
        Wait-LabPage 'AllAloud Web CI' $browserName $expectedHeadings 60
        if ($Suite -eq 'LargeDocument') {
            $phase = 'large-document-ready'
            Wait-LabPage 'AllAloud Web CI' $browserName 'Page has\s+2\s*headings' 60
            Record 'large-document-ready' 'passed' 'Page worker finished capture and engine announced two headings'
            for ($i=0; $i -lt 10; $i++) {
                foreach ($edgeCase in @(
                    @(("large-start-{0:D2}" -f $i),'Start\s+workload\s+sentinel','Insert+Alt+Home'),
                    @(("large-end-{0:D2}" -f $i),'End\s+workload\s+sentinel','Insert+Alt+End')
                )) {
                    try { Assert-Announcement $edgeCase[0] $edgeCase[1] { Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' $edgeCase[2] } }
                    catch { Record $edgeCase[0] 'failed' $_.Exception.Message; $failed = $true }
                }
            }
        } elseif ($Suite -in @('ChromeLandmarks','EdgeLandmarks')) {
            $phase = 'web-snapshot'
            Invoke-Lab snapshot --api ia2 --out (Join-Path $diag 'synthetic-page.ia2.json') --fixture $html
            $phase = 'web-landmark-reset'
            Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'Ctrl+Home'
            Assert-Announcement 'web-landmark-navigation' 'Cedar\s+landmark' { Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'r' }
            Assert-Announcement 'web-high-navigation-landmark' 'Juniper\s+navigation' { Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'r' }
            Assert-Announcement 'web-high-main-landmark' '\bmain region\b' { Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'r' }
            Assert-Announcement 'web-high-prior-landmark' 'Juniper\s+navigation' { Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'Shift+r' }
        } elseif ($Suite -in @('ChromeAddress','EdgeAddress')) {
            $title = 'AllAloud Web CI'
            $phase = 'address-document-ready'
            Record $phase 'passed' 'Reader published fixture document in intended browser window'
            foreach ($variant in @('settled','rapid','repeat')) {
                $phase = "address-$variant"
                $guard = Get-LabForeground
                if ($guard.process -ne $browserName -or $guard.title -notlike "*$title*") { throw 'Browser foreground not established' }
                if ($variant -eq 'settled') {
                    Invoke-Lab keys --allow $browserName --title $title 'Ctrl+L'
                    Wait-Condition {
                        $f = & $lab focus | ConvertFrom-Json
                        $f.control_type -eq 50004 -and !$f.in_document -and $f.name -match 'address|search'
                    } 'native omnibox focus' 8
                    Invoke-Lab keys --allow $browserName --title $title 'h' '1' '2' '3'
                } else {
                    # Same guarded injection process, no artificial focus-settling wait.
                    Invoke-Lab keys --allow $browserName --title $title 'Ctrl+L' 'h' '1' '2' '3'
                }
                $focus = & $lab focus | ConvertFrom-Json
                if ($focus.control_type -ne 50004 -or $focus.in_document -or $focus.name -notmatch 'address|search') {
                    throw 'Native provider does not identify the focused browser address edit'
                }
                # Disposable hosted desktop only, with synthetic clipboard sentinel.
                # Copy through the browser itself; never submit the string as a search.
                Set-Clipboard -Value 'AllAloud synthetic clipboard sentinel'
                Invoke-Lab keys --allow $browserName --title $title 'Ctrl+A' 'Ctrl+C'
                Wait-Condition { (Get-Clipboard -Raw) -cne 'AllAloud synthetic clipboard sentinel' } 'browser copied selected text' 5
                $actual = Get-Clipboard -Raw
                if ($actual -cne 'h123') {
                    Record $phase 'failed' 'Browser selected text differs from exact intended h123' @{copied_length=$actual.Length}
                    $failed = $true
                } else {
                    Record $phase 'passed' 'Browser independently copied exactly h123; UIA identifies native edit outside document' @{copied_exact=$true;control_type=$focus.control_type;in_document=$focus.in_document}
                }
                Set-Clipboard -Value 'AllAloud synthetic clipboard cleared'
                $phase = "address-return-$variant"
                Invoke-Lab keys --allow $browserName --title $title 'Escape'
                # Cycle native browser panes, using UIA rather than a fixed assumed F6 count.
                for ($i=0; $i -lt 6; $i++) {
                    Invoke-Lab keys --allow $browserName --title $title 'F6'
                    $f = & $lab focus | ConvertFrom-Json
                    if ($f.in_document -or $f.control_type -eq 50030) { break }
                }
                if (!$f.in_document -and $f.control_type -ne 50030) { throw 'Unable to return to fixture document via native pane navigation' }
                Assert-Announcement "address-return-$variant" 'Orchard\s+heading|Meadow\s+heading' {
                    Invoke-Lab keys --allow $browserName --title $title 'Ctrl+Home' 'h'
                }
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
            # Independent effects: retain a failed link result and continue.
            # Restore the exact original browser window and prove fresh browse-mode
            # navigation before each action, especially after a runner popup.
            $workflowWindow=$front
            foreach ($task in @(
                @{phase='web-task-link-effect'; nav='u'; name='Silver\s+link'; action='Enter'; expected='linked meadow'},
                @{phase='web-task-checkbox-effect'; nav='x'; name='Ruby\s+checkbox'; action='Space'; expected='checked true'},
                @{phase='web-task-submit-effect'; nav='b'; name='Amber\s+button'; action='Enter'; expected='submitted q true'}
            )) {
                $phase=$task.phase
                $stage='prerequisite'
                $observedLoss=$false
                $beforeAction=$null
                try {
                    $f=Get-LabForeground
                    if ($f.handle -ne $workflowWindow.handle -or $f.pid -ne $workflowWindow.pid) {
                        $repair=Invoke-LabDesktopPreflight (Join-Path $diag 'foreground.jsonl')
                        if ($repair -eq 'observe') {throw 'Original browser window displaced; no action sent'}
                        Wait-Front 'AllAloud Web CI'
                        Record 'runner-popup-recovery' 'info' "Before independent browser task: $repair"
                    }
                    $f=Get-LabForeground
                    if ($f.handle -ne $workflowWindow.handle -or $f.pid -ne $workflowWindow.pid -or $f.process -ne $browserName) {
                        throw 'Original browser window not restored; no action sent'
                    }
                    $initialTitle=$f.title
                    # Escape is the existing explicit forms-mode exit. Require a
                    # fresh heading receipt before issuing the action navigation.
                    Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'Escape' 'Ctrl+Home'
                    $before=@(Read-Speech).Count
                    Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'h'
                    Wait-Condition {
                        $f=Get-LabForeground
                        if ($f.handle -ne $workflowWindow.handle -or $f.pid -ne $workflowWindow.pid) {
                            throw 'Original browser window displaced during browse prerequisite'
                        }
                        if ($f.title -cne $initialTitle) {throw 'Document title changed during browse prerequisite; possible unintended input'}
                        @(Read-Speech | Select-Object -Skip $before | Where-Object { $_.text -match 'Orchard\s+heading|Meadow\s+heading' }).Count -gt 0
                    } 'fresh heading navigation before independent browser action'
                    $stage='target-navigation'
                    Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'Ctrl+Home'
                    $before=@(Read-Speech).Count
                    Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' $task.nav
                    Wait-Condition {
                        $f=Get-LabForeground
                        if ($f.handle -ne $workflowWindow.handle -or $f.pid -ne $workflowWindow.pid) {
                            throw 'Original browser window displaced during target navigation'
                        }
                        if ($f.title -cne $initialTitle) {throw 'Document title changed during target navigation; possible unintended input'}
                        @(Read-Speech | Select-Object -Skip $before | Where-Object { $_.text -match $task.name }).Count -gt 0
                    } "fresh virtual navigation to $($task.name)"
                    $beforeAction=Get-LabForeground
                    if ($beforeAction.process -ne $browserName -or $beforeAction.handle -ne $workflowWindow.handle -or $beforeAction.pid -ne $workflowWindow.pid) {
                        throw 'Original browser window displaced before action'
                    }
                    $stage='action-effect'
                    $repairsBefore=@($results | Where-Object name -eq 'runner-popup-recovery').Count
                    Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' $task.action
                    if (@($results | Where-Object name -eq 'runner-popup-recovery').Count -gt $repairsBefore) {
                        throw 'Original browser window displaced during guarded action delivery; no replay'
                    }
                    $expectedTitle='^AllAloud Web CI ' + [regex]::Escape($task.expected) + '(?:\s+[-—].*)?$'
                    Wait-Condition {
                        $f=Get-LabForeground
                        if ($f.handle -ne $beforeAction.handle -or $f.pid -ne $beforeAction.pid) {
                            throw 'Original browser window displaced during effect observation; no replay'
                        }
                        $f.process -eq $browserName -and $f.title -match $expectedTitle
                    } "independent local DOM effect $($task.expected)"
                    Record $phase 'passed' "Independent DOM effect: $($task.expected)"
                } catch {
                    $message=$_.Exception.Message
                    $f=Get-LabForeground
                    $observedLoss=$message -match 'Original browser window (displaced|not restored)' -or $f.handle -ne $workflowWindow.handle -or $f.pid -ne $workflowWindow.pid
                    $status=if ($observedLoss) {'blocked'} else {'failed'}
                    Record $phase $status $message @{foreground=$f;stage=$stage;original_foreground=$workflowWindow;action_foreground=$beforeAction}
                    $failed=$true
                }
            }
        } else {
        $phase = 'web-snapshot'
        Invoke-Lab snapshot --api ia2 --out (Join-Path $diag 'synthetic-page.ia2.json') --fixture $html
        $phase = 'web-page-ready'
        Wait-LabPage 'AllAloud Web CI' $browserName 'Page has.*2\s*headings' 60
        Record 'web-page-ready' 'passed' 'Reader published the virtual buffer in the intended browser window'
        foreach ($case in @(
            @('web-heading-navigation','Orchard\s+heading|Meadow\s+heading','h'),
            @('web-link-navigation','Silver\s+link','u'),
            @('web-button-navigation','Amber\s+button','b'),
            @('web-table-navigation','Quartz\s+table|Fruit','t'),
            @('web-list-navigation','Juniper\s+item|list of 2|list.*2 items','l'),
            @('web-checkbox-navigation','Ruby\s+checkbox','x'),
            @('web-medium-first-landmark','Juniper\s+navigation','r'),
            @('web-main-region','\bmain region\b','q'),
            @('web-navigation-landmark','Juniper\s+navigation','r'),
            @('web-form-navigation','Indigo\s+field','e')
        )) {
            $phase = $case[0]
            try {
                Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'Ctrl+Home'
                Assert-Announcement $case[0] $case[1] {
                    if ($case[0] -eq 'web-navigation-landmark') {
                        Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'r'
                    } else { Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' $case[2] }
                }
            } catch {
                Record $case[0] 'failed' $_.Exception.Message
                $failed = $true
            }
        }
        }
    }
} catch {
    $status = if ($phase -eq 'runner-session' -and $_.Exception.Message -match 'interactive Windows session|Native input desktop readiness not established') { 'blocked' } else { 'failed' }
    if ($_.Exception.Message -match '^Timed out: foreground window ' -and $phase -match 'startup|fixture-ready') {
        $frontFailure=Get-LabForeground
        if ($frontFailure.process -in @('SearchHost','StartMenuExperienceHost','WWAHost','WindowsTerminal','wsl','SystemPropertiesPerformance')) {
            $status='blocked'
        }
    }
    $existing=@($results | Where-Object { $_.name -eq $phase -and $_.status -ne 'info' })
    if (!$existing.Count) { Record $phase $status $_.Exception.Message }
    elseif ($existing[0].status -eq 'passed') {
        # Do not replace an observed pass with another outcome for the same ID.
        Record "$phase-followup-error" 'failed' $_.Exception.Message
    }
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
    foreach ($p in @($readerProcess,$fixtureProcess,$secondFixture,$browserProcess)) {
        if ($p) { $p.Refresh(); if (!$p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } }
    }
    if ($Suite -in @('Electron','Tauri') -and $applicationProcess) {
        try { $applicationProcess.Refresh(); if (!$applicationProcess.HasExited) { Stop-Process -Id $applicationProcess.Id -Force -ErrorAction Stop } }
        catch { Record 'framework-cleanup' 'failed' $_.Exception.Message; $failed=$true }
    }
    if ($Suite -eq 'Protected') {
        $phase = 'protected-diagnostic-redaction'
        $leak = $false
        $complete = (Test-Path $log) -and (Test-Path $debug) -and (@($results | Where-Object { $_.name -eq 'protected-input-delivered' -and $_.status -eq 'passed' }).Count -eq 1)
        foreach ($path in @($log,$debug,(Join-Path $readerTraceDirectory 'reader-startup-stdout.txt'),(Join-Path $readerTraceDirectory 'reader-startup-stderr.txt'))) {
            if (Test-Path $path) {
                if ((Get-Content -Raw $path) -match 'qx9vz7km') { $leak = $true }
                Remove-Item -LiteralPath $path -Force -ErrorAction Stop
            }
        }
        if ($leak) { Record $phase 'failed' 'Synthetic canary present in a discarded reader diagnostic'; $failed = $true }
        elseif (!$complete) { Record $phase 'blocked' 'Protected delivery or reader diagnostics missing'; $failed = $true }
        else { Record $phase 'passed' 'No contiguous canary in inspected diagnostics; raw reader logs discarded' }
    } elseif (Test-Path $debug) {
        & $lab latency $debug 2>&1 | Out-File (Join-Path $diag 'runtime-latency.txt')
        if ($LASTEXITCODE -ne 0) { Record 'runtime-latency-report' 'failed' 'Built-in analyzer failed'; $failed = $true }
    }
    if ($Suite -eq 'Protected' -and (Test-Path $settings)) {
        Remove-Item -LiteralPath $settings -Recurse -Force -ErrorAction Stop
    }
    $plan = Get-Content -Raw (Join-Path $PSScriptRoot 'qualification-plan.json') | ConvertFrom-Json -AsHashtable
    $expected = $plan[$Suite]
    if (!$expected) { throw "No qualification plan for suite $Suite" }
    foreach ($name in $expected) {
        if ($name -notin @($results | ForEach-Object { $_.name })) { Record $name 'not-reached' 'Prerequisite or earlier dependent step failed'; $failed = $true }
    }
    ConvertTo-Json -InputObject @($results.ToArray()) -Depth 6 | Set-Content -Encoding utf8 (Join-Path $diag 'live-results.json')
}
if ($failed -or @($results | Where-Object { $_.status -in @('failed','not-reached','blocked') }).Count) {
    throw "$Suite validation failed; see $diag"
}
exit 0
