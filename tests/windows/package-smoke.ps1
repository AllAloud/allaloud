param([Parameter(Mandatory)][ValidateSet('x64','arm64')][string]$Architecture)
$ErrorActionPreference = 'Stop'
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
    $names = @('okur.exe','okur-ui.exe','LICENSE','NOTICE','README.md','xa11y-LICENSE','QUICKSTART.txt','START-ALLALOUD.cmd','STOP-ALLALOUD.cmd','START-SAFE.cmd','SETUP-NATURAL-VOICES.cmd','BUILD.json')
    $seen = @()
    foreach ($line in Get-Content (Join-Path $Path 'SHA256SUMS.txt')) {
        if ($line -notmatch '^([a-f0-9]{64})  ([^\\/]+)$') { throw "Bad checksum entry: $line" }
        $expected = $Matches[1]; $name = $Matches[2]
        if ($name -notin $names -or $name -in $seen) { throw "Unexpected checksum file: $name" }
        $seen += $name
        if ((Get-FileHash (Join-Path $Path $name) -Algorithm SHA256).Hash -ine $expected) { throw "Checksum mismatch: $name" }
    }
    foreach ($name in $names) { if ($name -notin $seen) { throw "Missing checksummed file: $name" } }
    $build = Get-Content -Raw (Join-Path $Path 'BUILD.json') | ConvertFrom-Json
    if ($build.architecture -ne $Architecture -or $build.commit -ne (git rev-parse HEAD)) { throw 'Package provenance mismatch' }
}
function Test-Launchers([string]$Path,[string]$Name,[string]$StartName = "START-ALLALOUD.cmd") {
    if (Get-Process okur -ErrorAction SilentlyContinue) { throw 'Unexpected reader process already running' }
    $start = Join-Path $Path $StartName
    $stop = Join-Path $Path 'STOP-ALLALOUD.cmd'
    $launcher = $null
    $stopper = $null
    try {
        $launcher = Start-Process cmd.exe -ArgumentList ('/d /c call "' + $start + '"') -PassThru -RedirectStandardOutput (Join-Path $diag "$Name-start.txt") -RedirectStandardError (Join-Path $diag "$Name-start-error.txt")
        $deadline = [Diagnostics.Stopwatch]::StartNew()
        do {
            $launcher.Refresh()
            if ($launcher.HasExited) { throw "Start launcher exited early: $($launcher.ExitCode)" }
            $running = @(Get-Process okur -ErrorAction SilentlyContinue)
            if ($running.Count -eq 1 -and (Get-Process okur-ui -ErrorAction SilentlyContinue)) { break }
            Start-Sleep -Milliseconds 200
        } while ($deadline.Elapsed.TotalSeconds -lt 55)
        if (!(Get-Process okur-ui -ErrorAction SilentlyContinue) -or $running.Count -ne 1) { throw 'Reader and UI did not become ready' }
        $stopper = Start-Process cmd.exe -ArgumentList ('/d /c call "' + $stop + '"') -PassThru -RedirectStandardOutput (Join-Path $diag "$Name-stop.txt") -RedirectStandardError (Join-Path $diag "$Name-stop-error.txt")
        if (!$stopper.WaitForExit(15000) -or $stopper.ExitCode -ne 0) { throw 'Stop launcher failed' }
        if (!$launcher.WaitForExit(15000) -or $launcher.ExitCode -ne 0) { throw 'Start launcher did not exit cleanly' }
        if (Get-Process okur -ErrorAction SilentlyContinue) { throw 'Reader still running' }
        Record $Name 'passed' 'Actual start and emergency stop launchers'
    } finally {
        foreach ($proc in @($launcher,$stopper)) {
            if ($proc -and !$proc.HasExited) { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue }
        }
        # Isolated hosted runner only: no pre-existing reader was allowed.
        Get-Process okur,okur-ui -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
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
    if (@($results | Where-Object name -eq $phase).Count) {Record 'package-validation-followup' 'failed' $_.Exception.Message}
    else {Record $phase 'failed' $_.Exception.Message}
    throw
} finally {
    if ($share) { Remove-SmbShare -Name $share.Name -Force -ErrorAction SilentlyContinue }
    Remove-Item $base -Recurse -Force -ErrorAction SilentlyContinue
    foreach ($name in @('plain','path with spaces','safe-start','unc')) {
        if ($name -notin @($results | ForEach-Object name)) {Record $name 'not-reached' 'Earlier dependent package step failed'}
    }
    ConvertTo-Json -InputObject @($results.ToArray()) -Depth 4 | Set-Content -Encoding utf8 (Join-Path $diag 'package-results.json')
    (Get-FileHash $zip -Algorithm SHA256).Hash.ToLowerInvariant() + '  ' + (Split-Path $zip -Leaf) | Set-Content -Encoding ascii (Join-Path $diag 'zip-sha256.txt')
}
