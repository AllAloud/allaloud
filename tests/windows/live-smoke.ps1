param([ValidateSet('Desktop','Chrome','Edge','Performance','Advanced','Recovery','Notepad','Explorer','ChromeModes','EdgeModes','LargeDocument','Storm','Profiles','OwnUi','Notification','Switch','Crash','Settings','Electron','Tauri','ChromeLandmarks','EdgeLandmarks')][string]$Suite='Desktop',[string]$FixtureExecutable='')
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
$secondFixture = $null
$journal = Join-Path $diag 'fixture-events.jsonl'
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
function Read-FixtureEvents {
    if (Test-Path $journal) {
        foreach ($line in Get-Content $journal) {
            try { ConvertFrom-Json $line -ErrorAction Stop } catch {}
        }
    }
}
function Start-TestFixture([string]$Script,[string]$Suffix='fixture',[string]$Title='') {
    $path = Join-Path $root "tests/windows/$Script"
    $argsForFixture = @('-NoProfile','-STA','-ExecutionPolicy','Bypass','-File',('"' + $path + '"'),'-Journal',('"' + $journal + '"'))
    if ($Title) { $argsForFixture += @('-Title',('"' + $Title + '"')) }
    Start-Process $fixtureShell -ArgumentList $argsForFixture -PassThru -RedirectStandardOutput (Join-Path $diag "$Suffix-stdout.txt") -RedirectStandardError (Join-Path $diag "$Suffix-stderr.txt")
}
function Assert-Announcement([string]$Name,[string]$Pattern,[scriptblock]$Action) {
    $script:phase = $Name
    $before = @(Read-Speech).Count
    $fixtureBefore = @(Read-FixtureEvents).Count
    $repairBefore = @($results | Where-Object name -eq 'runner-popup-recovery').Count
    $start = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    & $Action
    Wait-Condition { ((@(Read-Speech) | Select-Object -Skip $before | Where-Object { $_.t_ms -ge $start } | ForEach-Object text) -join ' ') -match $Pattern } $Name
    $fresh = @(Read-Speech | Select-Object -Skip $before | Where-Object { $_.t_ms -ge $start })
    $matching = @($fresh | Where-Object { $_.text -match $Pattern })
    $latency = if ($matching.Count -gt 0) { [long]$matching[0].t_ms - $start } else { $null }
    $readerProcess.Refresh()
    if ($Name -like 'focus-sample-*') {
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
    if (!$readerProcess) { Record 'graceful-stop' 'blocked' 'Reader was not started'; return }
    $readerProcess.Refresh()
    if ($readerProcess.HasExited) { throw "Reader exited unexpectedly: $($readerProcess.ExitCode)" }
    & $reader quit
    if ($LASTEXITCODE -ne 0) { throw 'Reader quit command failed' }
    Wait-Condition { $readerProcess.Refresh(); $readerProcess.HasExited } 'reader graceful stop'
    if ($readerProcess.ExitCode -ne 0) { throw "Reader exited with $($readerProcess.ExitCode)" }
    Record 'graceful-stop' 'passed' 'Reader exited'
}
function Start-LabReader([string]$Layout='desktop',[string]$Name='reader-startup') {
    $script:phase = $Name
    $start = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    $readerArgs = @('run','--engine','no-speech','--keyboard-layout',$Layout,'--typing-echo','characters','--settings',('"' + $settings + '"'),'--speech-log',('"' + $log + '"'),'--debug-log',('"' + $debug + '"'))
    if ($Suite -in @('LargeDocument','Electron','Tauri')) { $readerArgs += @('--set','read_page_on_load=false') }
    if ($Suite -in @('Chrome','Edge')) { $readerArgs += @('--set','web_verbosity=medium') }
    if ($Suite -in @('ChromeLandmarks','EdgeLandmarks')) { $readerArgs += @('--set','web_verbosity=high') }
    $script:readerProcess = Start-Process $reader -ArgumentList $readerArgs -PassThru -RedirectStandardOutput (Join-Path $diag "$Name-stdout.txt") -RedirectStandardError (Join-Path $diag "$Name-stderr.txt")
    Wait-Condition {
        $readerProcess.Refresh()
        if ($readerProcess.HasExited) { throw "Reader exited: $($readerProcess.ExitCode)" }
        (Test-Path $debug) -and ((Get-Content -Raw $debug) -match 'keyboard hook installed successfully')
    } 'reader keyboard hook initialization'
    Record $Name 'passed' 'Keyboard hook installed; not audible readiness' @{launch_to_hook_observed_ms=([DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()-$start)}
}

try {
    if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
        throw 'Automated desktop harness is restricted to disposable GitHub-hosted runners'
    }
    $session = (Get-Process -Id $PID).SessionId
    Record 'runner-session' 'info' "Session=$session UserInteractive=$([Environment]::UserInteractive) Architecture=$env:PROCESSOR_ARCHITECTURE Image=$env:ImageVersion"
    if ($session -eq 0 -or ![Environment]::UserInteractive) { throw 'Runner lacks an interactive Windows session' }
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
            foreach ($group in $groups) {
                $phase = 'advanced-group-setup'
                try { & $group } catch { Record $phase 'failed' $_.Exception.Message; $failed = $true }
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
        $beforeFocus = & $lab focus
        Invoke-Lab keys --allow 'SystemSettings,ApplicationFrameHost' --title 'Settings' 'Tab'
        Wait-Condition { (& $lab focus | Out-String) -ne ($beforeFocus | Out-String) } 'Windows Settings Tab changes UIA focus'
        Assert-Announcement 'windows-settings-focus' 'Settings|Search|Home|System|Bluetooth|Network|Personalization|Apps|Accounts' { Invoke-Lab keys --allow 'SystemSettings,ApplicationFrameHost' --title 'Settings' 'Insert+Tab' }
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
        } else {
            Invoke-Lab keys --allow $appName --title $title 'Down'
            Assert-Announcement 'explorer-selection' 'AllAloudSyntheticDocument' { Invoke-Lab keys --allow $appName --title $title 'Insert+Tab' }
        }
        $phase = 'application-close'
        Invoke-Lab keys --allow $appName --title $title 'Alt+F4'
        Record 'application-close' 'info' 'Close key sent to synthetic window; process exit not asserted'
    } else {
        $phase = 'browser-startup'
        $chrome = @("$env:ProgramFiles\Google\Chrome\Application\chrome.exe","${env:ProgramFiles(x86)}\Google\Chrome\Application\chrome.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
        $edge = @("$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe","${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
        $browser = if ($Suite -in @('Chrome','ChromeModes','ChromeLandmarks','LargeDocument')) { $chrome } else { $edge }
        if (!$browser) { throw "Required browser $Suite not installed" }
        $html = Join-Path $diag 'web-fixture.html'
        '<!doctype html><html lang="en"><title>AllAloud Web CI</title><h1>Orchard heading</h1><p>Test page</p><a href="#end">Silver link</a><h2 id="end">Meadow heading</h2><button>Amber button</button><section role="region" aria-label="Cedar landmark"><p>Region content</p></section><nav aria-label="Juniper navigation"><a href="#end">Go to meadow</a></nav><main><table><caption>Quartz table</caption><tr><th>Fruit</th><th>Count</th></tr><tr><td>Pear</td><td>3</td></tr></table><ul><li>Juniper item</li><li>Maple item</li></ul><label>Indigo field<input type="text" oninput="document.title=&quot;AllAloud Web CI typed &quot;+this.value;document.getElementById(&quot;status&quot;).textContent=&quot;Cobalt update &quot;+this.value"></label><div id="status" role="status" aria-live="polite"></div><label><input type="checkbox">Ruby checkbox</label></main></html>' | Set-Content -Encoding utf8 $html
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
            Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'Ctrl+Home'
            Assert-Announcement 'web-landmark-navigation' 'Cedar\s+landmark' { Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'r' }
            Assert-Announcement 'web-high-navigation-landmark' 'Juniper\s+navigation' { Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'r' }
            Assert-Announcement 'web-high-main-landmark' '\bmain region\b' { Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'r' }
            Assert-Announcement 'web-high-prior-landmark' 'Juniper\s+navigation' { Invoke-Lab keys --allow $browserName --title 'AllAloud Web CI' 'Shift+r' }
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
    foreach ($p in @($readerProcess,$fixtureProcess,$secondFixture,$browserProcess)) {
        if ($p) { $p.Refresh(); if (!$p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } }
    }
    if ($Suite -in @('Electron','Tauri') -and $applicationProcess) {
        try { $applicationProcess.Refresh(); if (!$applicationProcess.HasExited) { Stop-Process -Id $applicationProcess.Id -Force -ErrorAction Stop } }
        catch { Record 'framework-cleanup' 'failed' $_.Exception.Message; $failed=$true }
    }
    if (Test-Path $debug) {
        & $lab latency $debug 2>&1 | Out-File (Join-Path $diag 'runtime-latency.txt')
        if ($LASTEXITCODE -ne 0) { Record 'runtime-latency-report' 'failed' 'Built-in analyzer failed'; $failed = $true }
    }
    $expected = @('reader-startup','graceful-stop')
    if ($Suite -in @('Desktop','Performance','Storm')) {
        $expected += 'fixture-startup'
        if ($Suite -eq 'Storm') { $expected += @('storm-initial-focus','storm-delivery','storm-input','storm-recovery-focus','storm-recovery-navigation') }
        else {
        $expected += @('fixture-initial-tab','fixture-initial-backtab','window-title-hotkey','focused-button','tab-navigation','native-dialog','edit-focus')
        if ($Suite -eq 'Desktop') { $expected += @('checkbox-focus','checkbox-state','radio-focus','radio-selection','slider-focus','slider-value','slider-value-delivered','slider-paced-value','slider-paced-value-delivered','multiline-focus') }
        else { $expected += @(0..29 | ForEach-Object { "focus-sample-{0:D3}" -f $_ }) }
        }
    } elseif ($Suite -eq 'Advanced') {
        $expected += @('fixture-startup','native-text-focus','native-character','native-word','native-selection','typing-echo','native-multiline-focus','native-line','native-list-focus','native-list-next','native-tree-focus','native-tree-child','native-tree-child-delivered','native-grid-focus','native-grid-cell','native-menu','native-menu-nested','native-menu-leaf')
    } elseif ($Suite -eq 'Recovery') {
        $expected += @('fixture-startup','recovery-initial-tab','recovery-initial-backtab','recovery-initial-focus','fixture-close','fixture-restart','recovery-focus','recovery-navigation')
    } elseif ($Suite -eq 'Profiles') {
        $expected += @('fixture-startup','profile-initial-tab','profile-initial-backtab','laptop-title','laptop-insert-compatible','laptop-focus','typing-profile-cycle')
    } elseif ($Suite -eq 'OwnUi') {
        $expected += @('fixture-startup','settings-center','settings-center-keyboard','quick-settings','quick-settings-keyboard','voice-profile-dialog','voice-profile-dialog-keyboard')
    } elseif ($Suite -eq 'Notification') {
        $expected += @('fixture-startup','notification-button','uia-notification','uia-notification-delivered')
    } elseif ($Suite -eq 'Switch') {
        $expected += @('fixture-startup','second-fixture-startup','app-switch-first','app-switch-first-delivered','app-switch-second','app-switch-second-delivered')
    } elseif ($Suite -eq 'Crash') {
        $expected += @('fixture-startup','pre-crash-focus','forced-reader-crash','crash-keyboard-pass-through','reader-restart','restart-foreground','restart-focus')
    } elseif ($Suite -in @('Electron','Tauri')) {
        $expected += @('framework-startup','framework-page-ready','framework-title','framework-heading','framework-link','framework-button','framework-activation','framework-action-delivered')
        if ($Suite -eq 'Tauri') { $expected += 'framework-updated-uia' }
    } elseif ($Suite -eq 'Settings') {
        $expected += @('settings-startup','windows-settings-title','windows-settings-focus')
    } elseif ($Suite -eq 'Notepad') {
        $expected += @('application-startup','application-title','notepad-line')
    } elseif ($Suite -eq 'Explorer') {
        $expected += @('application-startup','explorer-initial-focus','application-title','explorer-selection')
    } elseif ($Suite -eq 'LargeDocument') {
        $expected += 'large-document-ready'
        $expected += @(0..9 | ForEach-Object { "large-start-{0:D2}" -f $_; "large-end-{0:D2}" -f $_ })
    } elseif ($Suite -in @('ChromeLandmarks','EdgeLandmarks')) {
        $expected += @('web-landmark-navigation','web-high-navigation-landmark','web-high-main-landmark','web-high-prior-landmark')
    } elseif ($Suite -in @('ChromeModes','EdgeModes')) {
        $expected += @('forms-edit-navigation','dynamic-live-region','forms-input-delivered','browse-mode-restored')
    } else {
        $expected += @('web-page-ready','web-heading-navigation','web-link-navigation','web-button-navigation','web-table-navigation','web-list-navigation','web-form-navigation','web-checkbox-navigation','web-medium-first-landmark','web-main-region','web-navigation-landmark')
    }
    foreach ($name in $expected) {
        if ($name -notin @($results | ForEach-Object { $_.name })) { Record $name 'not-reached' 'Prerequisite or earlier dependent step failed'; $failed = $true }
    }
    ConvertTo-Json -InputObject @($results.ToArray()) -Depth 6 | Set-Content -Encoding utf8 (Join-Path $diag 'live-results.json')
}
if ($failed -or @($results | Where-Object { $_.status -in @('failed','not-reached','blocked') }).Count) {
    throw "$Suite validation failed; see $diag"
}
exit 0
