param([Parameter(Mandatory)][ValidateSet('x64','arm64')][string]$Architecture,
      [switch]$ArtifactOnly)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted') {
    throw 'Portable launcher qualification requires an isolated hosted Windows runner'
}
# Ordinary package smoke never installs system-wide third-party software.
$env:ALLALOUD_SKIP_VOICE_SETUP = '1'
$diag = (New-Item -ItemType Directory -Force diagnostics).FullName
$base = Join-Path $env:RUNNER_TEMP ("AllAloud-package-" + [guid]::NewGuid())
$results = [Collections.Generic.List[object]]::new()
$share = $null
$phase='plain'
$zip = (Resolve-Path "dist/AllAloud-Windows-$Architecture.zip").Path
function Record($name,$status,$detail) {
    $results.Add(@{name=$name;status=$status;detail=$detail})
    Write-Host "[$status] $name - $detail"
}
function Verify-Package([string]$Path) {
    $names = @('okur.exe','okur-ui.exe','LICENSE','NOTICE','README.md','xa11y-LICENSE','QUICKSTART.txt','ALPHA-TEST-GUIDE.txt','START-ALLALOUD.cmd','STOP-ALLALOUD.cmd','START-SAFE.cmd','SETUP-NATURAL-VOICES.cmd','BUILD.json')
    $seen = @()
    foreach ($line in Get-Content (Join-Path $Path 'SHA256SUMS.txt')) {
        if ($line -notmatch '^([a-f0-9]{64})  ([^\\/]+)$') { throw "Bad checksum entry: $line" }
        $expected = $Matches[1]; $name = $Matches[2]
        if ($name -notin $names -or $name -in $seen) { throw "Unexpected checksum file: $name" }
        $seen += $name
        if ((Get-FileHash (Join-Path $Path $name) -Algorithm SHA256).Hash -ine $expected) { throw "Checksum mismatch: $name" }
    }
    foreach ($name in $names) { if ($name -notin $seen) { throw "Missing checksummed file: $name" } }
    $expectedNames=@($names)+@('SHA256SUMS.txt')
    $entries=@(Get-ChildItem -LiteralPath $Path -Force)
    if ($entries.Count -ne $expectedNames.Count -or @($entries | Where-Object { $_.PSIsContainer -or $_.Name -cnotin $expectedNames }).Count -ne 0) { throw 'Unexpected archive contents' }
    $build = Get-Content -Raw (Join-Path $Path 'BUILD.json') | ConvertFrom-Json
    if ($build.architecture -ne $Architecture -or $build.commit -ne (git rev-parse HEAD)) { throw 'Package provenance mismatch' }
    $native=Get-Content -Raw -LiteralPath 'target/release/native-build.json' | ConvertFrom-Json
    if ($build.compiled_commit -cne $native.compiled_commit -or $build.build_inputs -cne $native.build_inputs -or $build.pe_machine -ne $native.machine -or $build.commit -cne $native.commit) { throw 'Package/native build provenance mismatch' }
    foreach($binary in @('okur.exe','okur-ui.exe')){
        if ((Get-FileHash -LiteralPath (Join-Path $Path $binary)).Hash -ine $native.files.$binary) { throw "Package native binary hash mismatch: $binary" }
    }
}
# Explicit artifact-only mode deliberately has no positive runtime gate.
# It runs before the audio probe or any portable reader process creation.
if ($ArtifactOnly) {
    $receipt=[ordered]@{
        classification='UNQUALIFIED_SUPERVISED_GUEST_TEST_ONLY'
        source=(git rev-parse HEAD).Trim()
        architecture=$Architecture
        archive_sha256=(Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
        static_archive_verification=$false
        ordinary_startup='not-tested'
        native_audio='not-tested'
        keyboard_admission='not-tested'
        independent_stop='not-tested'
        gui_acceptance='not-tested'
        alpha_release='HOLD'
    }
    try {
        $sidecar=(Get-Content -Raw -LiteralPath ($zip+'.sha256')).Trim()
        if ($sidecar -cne ($receipt.archive_sha256+'  '+(Split-Path $zip -Leaf))) { throw 'Archive SHA-256 sidecar mismatch' }
        foreach($name in @('plain','path with spaces')){
            $path=Join-Path $base $name
            Expand-Archive -LiteralPath $zip -DestinationPath $path
            Verify-Package $path
        }
        $receipt.static_archive_verification=$true
        Write-Host 'UNQUALIFIED guest package static verification only; no runtime or alpha acceptance'
    } finally {
        $receipt | ConvertTo-Json -Depth 5 | Set-Content -Encoding utf8 (Join-Path $diag 'guest-package-verification.json')
        Remove-Item -LiteralPath $base -Recurse -Force -ErrorAction SilentlyContinue
    }
    return
}
# Independent same-runner check, using the existing sealed native lab
# binary. A missing endpoint is an environmental blocker, never a pass.
$lab=(Resolve-Path 'target/release/okur-lab.exe').Path
$probe=& $lab wait-silence --onset-ms 600 --quiet-ms 200 --max-ms 1500 2>&1
$probeExit=$LASTEXITCODE
$probe | Out-File (Join-Path $diag 'package-audio-endpoint-probe.txt')
$missingEndpoint=($probeExit -ne 0 -and ($probe -join ' ') -match 'Failed to get default audio endpoint.*0x80070490')
function Confirm-OwnedProcess($Process,[int]$ParentId,[string]$ExpectedImage) {
    $handle=$Process.Handle
    $Process.Refresh()
    if ($handle -eq [IntPtr]::Zero -or $Process.HasExited -or $Process.SessionId -ne [Diagnostics.Process]::GetCurrentProcess().SessionId) { throw 'Original process identity unavailable' }
    $native=Get-CimInstance Win32_Process -Filter ("ProcessId="+$Process.Id)
    if (!$native -or $native.ParentProcessId -ne $ParentId) { throw 'Original process parent mismatch' }
    if ((Get-FileHash -LiteralPath $Process.MainModule.FileName -Algorithm SHA256).Hash -ne (Get-FileHash -LiteralPath $ExpectedImage -Algorithm SHA256).Hash) { throw 'Original process image mismatch' }
    if ($Process.HasExited -or $Process.Handle -ne $handle) { throw 'Original process identity changed' }
}
function Test-Launchers([string]$Path,[string]$Name,[string]$StartName = "START-ALLALOUD.cmd") {
    if (Get-Process okur,okur-ui -ErrorAction SilentlyContinue) { throw 'Unexpected reader or UI already running' }
    $start = Join-Path $Path $StartName
    $stop = Join-Path $Path 'STOP-ALLALOUD.cmd'
    $startLog=Join-Path $diag "$Name-start.txt"
    # The real launcher pauses after refusal for a human. Give only this
    # hosted child an empty stdin so a failed start cannot wait for a key.
    $emptyInput=Join-Path $base 'launcher-empty-stdin.txt'
    [IO.File]::WriteAllBytes($emptyInput,[byte[]]@())
    $launcher = $null
    $stopper = $null
    $reader = $null
    $ui = $null
    $duplicate = $null
    $ready = $false
    try {
        $launcher = Start-Process cmd.exe -ArgumentList ('/d /c call "' + $start + '"') -PassThru -RedirectStandardInput $emptyInput -RedirectStandardOutput $startLog -RedirectStandardError (Join-Path $diag "$Name-start-error.txt")
        $deadline = [Diagnostics.Stopwatch]::StartNew()
        do {
            $launcher.Refresh()
            if ($launcher.HasExited) {
                # A refusal is still not a successful launcher test. Record
                # the narrow cause only with independent endpoint evidence
                # and the original launch's precise diagnostic.
                if ($missingEndpoint -and $launcher.ExitCode -eq 1 -and (Test-Path -LiteralPath $startLog)) {
                    $log=Get-Content -Raw -LiteralPath $startLog
                    if ($log -match 'OneCore default render initialization failed[^\r\n]*-2147023728' -and $log -match 'keyboard hook not installed' -and $log -notmatch 'ALLALOUD_PORTABLE_READY' -and !(Get-Process okur,okur-ui -ErrorAction SilentlyContinue)) {
                        Record $Name 'blocked' 'Independent native probe confirms absent default render endpoint (0x80070490); exact launcher refused before keyboard admission, no residual process; positive product startup remains unqualified'
                        throw 'Hosted default audio endpoint unavailable; ordinary startup acceptance blocked'
                    }
                }
                throw "Original start launcher exited before admission: $($launcher.ExitCode); see retained native readiness diagnostics"
            }
            if ($reader -and $reader.HasExited) { throw "Original reader exited before admission: $($reader.ExitCode); see retained native readiness diagnostics" }
            $running = @(Get-Process okur -ErrorAction SilentlyContinue)
            $helpers = @(Get-Process okur-ui -ErrorAction SilentlyContinue)
            if ($running.Count -eq 1 -and !$reader) {
                Confirm-OwnedProcess $running[0] $launcher.Id (Join-Path $Path 'okur.exe')
                $reader=$running[0]
            }
            if ($reader -and $helpers.Count -eq 1 -and !$ui) {
                Confirm-OwnedProcess $helpers[0] $reader.Id (Join-Path $Path 'okur-ui.exe')
                $ui=$helpers[0]
            }
            if ($reader -and $ui -and !$reader.HasExited -and !$ui.HasExited -and (Test-Path $startLog)) {
                if ((Get-Content -LiteralPath $startLog) -ccontains 'ALLALOUD_PORTABLE_READY') {
                    $ready=$true
                    break
                }
            }
            Start-Sleep -Milliseconds 200
        } while ($deadline.Elapsed.TotalSeconds -lt 65)
        if (!$ready) { throw 'Original native reader/UI admission receipt missing' }
        Confirm-OwnedProcess $reader $launcher.Id (Join-Path $Path 'okur.exe')
        Confirm-OwnedProcess $ui $reader.Id (Join-Path $Path 'okur-ui.exe')
        if ($Name -eq 'plain') {
            # A duplicate start must refuse without altering the original
            # reader, even with a different candidate settings folder.
            $duplicateSettings=Join-Path $base 'duplicate-must-not-create'
            $duplicate=Start-Process (Join-Path $Path 'okur.exe') -ArgumentList ('beta-start --settings "'+$duplicateSettings+'"') -PassThru -RedirectStandardOutput (Join-Path $diag 'duplicate-start.txt') -RedirectStandardError (Join-Path $diag 'duplicate-start-error.txt')
            if (!$duplicate.WaitForExit(5000) -or $duplicate.ExitCode -eq 0 -or (Test-Path $duplicateSettings)) { throw 'Duplicate portable startup was not safely refused' }
            Confirm-OwnedProcess $reader $launcher.Id (Join-Path $Path 'okur.exe')
            Confirm-OwnedProcess $ui $reader.Id (Join-Path $Path 'okur-ui.exe')
            if (@(Get-Process okur -ErrorAction SilentlyContinue).Count -ne 1) { throw 'Duplicate reader remained' }
            Record 'duplicate-start' 'passed' 'Original retained reader/helper unchanged; duplicate refused before settings creation'
        }
        $stopper = Start-Process cmd.exe -ArgumentList ('/d /c call "' + $stop + '"') -PassThru -RedirectStandardOutput (Join-Path $diag "$Name-stop.txt") -RedirectStandardError (Join-Path $diag "$Name-stop-error.txt")
        if (!$stopper.WaitForExit(15000) -or $stopper.ExitCode -ne 0) { throw 'Portable stop launcher failed' }
        if (!$launcher.WaitForExit(15000) -or $launcher.ExitCode -ne 0) { throw 'Start launcher did not exit cleanly' }
        if (!$reader.WaitForExit(2000) -or $reader.ExitCode -ne 0 -or !$ui.WaitForExit(2000) -or $ui.ExitCode -ne 0) { throw 'Original reader/helper clean exit not established' }
        if (Get-Process okur,okur-ui -ErrorAction SilentlyContinue) { throw 'Reader or helper still running' }
        if ($Name -eq 'plain') {
            $absent = Start-Process (Join-Path $Path 'okur.exe') -ArgumentList 'quit-portable' -PassThru -RedirectStandardOutput (Join-Path $diag 'absent-stop.txt') -RedirectStandardError (Join-Path $diag 'absent-stop-error.txt')
            try {
                if (!$absent.WaitForExit(5000) -or $absent.ExitCode -eq 0) { throw 'Missing portable stop endpoint was not refused' }
            } finally {
                if (!$absent.HasExited) { $absent.Kill(); [void]$absent.WaitForExit(2000) }
                $absent.Dispose()
            }
            Record 'absent-stop' 'passed' 'No portable endpoint; explicit failure without legacy pipe fallback'
        }
        Record $Name 'passed' 'Original native admission marker, exact retained process identities, scoped stop and clean exit; not acoustic proof'
    } finally {
        # Only retained original children may be cleaned up. A failed case
        # remains a failed case; never kill by image name or arbitrary PID.
        if ($reader -and !$reader.HasExited) {
            & (Join-Path $Path 'okur.exe') quit-portable | Out-Null
            [void]$reader.WaitForExit(15000)
        }
        foreach ($proc in @($duplicate,$reader,$ui,$launcher,$stopper)) {
            if ($proc) {
                if (!$proc.HasExited) {
                    Write-Warning ("Forced cleanup of retained process after failure: "+$proc.Id)
                    $proc.Kill()
                    [void]$proc.WaitForExit(2000)
                }
                $proc.Dispose()
            }
        }
    }
}
try {
    foreach ($name in @('plain','path with spaces')) {
        $phase=$name
        $path = Join-Path $base $name
        Expand-Archive $zip -DestinationPath $path
        Verify-Package $path
        Test-Launchers $path $name
        if ($name -eq "plain") { $phase='safe-start'; Test-Launchers $path "safe-start" "START-SAFE.cmd" }
    }
    $phase='unc'
    $name = 'AllAloudLab' + [guid]::NewGuid().ToString('N')
    if (!(Get-Command New-SmbShare -ErrorAction SilentlyContinue)) {
        Record 'unc' 'blocked' 'SMB share cmdlets unavailable'
    } else {
        $account = [Security.Principal.WindowsIdentity]::GetCurrent().Name
        try {
            $share = New-SmbShare -Name $name -Path $base -FullAccess $account -ErrorAction Stop
        } catch {
            Record 'unc' 'blocked' ("Hosted SMB share unavailable: " + $_.Exception.Message)
        }
        if ($share) {
            $unc = "\\localhost\$name\path with spaces"
            if (!(Test-Path (Join-Path $unc 'START-ALLALOUD.cmd'))) { throw 'Created share but cannot read package over UNC' }
            Verify-Package $unc
            Test-Launchers $unc 'unc'
        }
    }
} catch {
    $existing=@($results | Where-Object name -eq $phase)
    if ($existing.Count -eq 0) { Record $phase 'failed' $_.Exception.Message }
    elseif (@($existing | Where-Object status -eq 'blocked').Count -eq 0) { Record 'package-validation-followup' 'failed' $_.Exception.Message }
    # Blocked still throws, preserving the mandatory CI failure.
    throw
} finally {
    if ($share) { Remove-SmbShare -Name $share.Name -Force -ErrorAction SilentlyContinue }
    Remove-Item $base -Recurse -Force -ErrorAction SilentlyContinue
    foreach ($name in @('plain','path with spaces','safe-start','unc','duplicate-start','absent-stop')) {
        if ($name -notin @($results | ForEach-Object name)) {Record $name 'not-reached' 'Earlier dependent package step failed'}
    }
    ConvertTo-Json -InputObject @($results.ToArray()) -Depth 4 | Set-Content -Encoding utf8 (Join-Path $diag 'package-results.json')
    (Get-FileHash $zip -Algorithm SHA256).Hash.ToLowerInvariant() + '  ' + (Split-Path $zip -Leaf) | Set-Content -Encoding ascii (Join-Path $diag 'zip-sha256.txt')
}
