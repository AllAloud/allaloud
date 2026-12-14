# Isolated hosted ARM64 qualification. Positive runs use only a native
# benign stand-in; the actual reader is tested solely for refused readiness.
param([Parameter(Mandatory)][string]$Bundle,[Parameter(Mandatory)][string]$Receipt)
$ErrorActionPreference='Stop'
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $PSVersionTable.PSVersion.Major -ne 5 -or $PSVersionTable.PSVersion.Minor -ne 1 -or
    [System.Runtime.InteropServices.RuntimeInformation, mscorlib]::ProcessArchitecture.ToString() -ne 'Arm64' -or
    [System.Runtime.InteropServices.RuntimeInformation, mscorlib]::OSArchitecture.ToString() -ne 'Arm64' -or
    ![Environment]::UserInteractive) { throw 'Isolated hosted native ARM64 PS5.1 required' }
$source=(git rev-parse HEAD).Trim()
$bundle=(Resolve-Path -LiteralPath $Bundle).Path
$manifest=Get-Content -Raw -LiteralPath (Join-Path $bundle 'build-manifest.json') | ConvertFrom-Json
$actual=Join-Path $bundle 'okur.exe'
$actualHash=(Get-FileHash -LiteralPath $actual -Algorithm SHA256).Hash
$runner=Join-Path $bundle 'run-prebuilt-native-reading.ps1'
$observer=Join-Path $bundle 'observe-native-reading.ps1'
$profile=Join-Path $bundle 'supervised-portable-profile.toml'
$runnerHash=(Get-FileHash -LiteralPath $runner -Algorithm SHA256).Hash
$observerHash=(Get-FileHash -LiteralPath $observer -Algorithm SHA256).Hash
$uiHash=(Get-FileHash -LiteralPath (Join-Path $bundle 'okur-ui.exe') -Algorithm SHA256).Hash
if ($source -cne $env:GITHUB_SHA -or $manifest.source -cne $source -or
    $manifest.architecture -cne 'arm64' -or $manifest.executable_sha256 -ne $actualHash -or
    $manifest.ui_executable_sha256 -ne $uiHash -or $manifest.runner_sha256 -ne $runnerHash -or
    $manifest.observer_sha256 -ne $observerHash -or
    $manifest.profile_sha256 -ne (Get-FileHash -LiteralPath $profile -Algorithm SHA256).Hash -or
    $manifest.ordinary_supervision_contract -cne 'supervised-portable-v1') { throw 'Exact source bundle refused' }
foreach ($script in @($runner,$observer,$PSCommandPath)) {
 $tokens=$null; $errors=$null
 [void][System.Management.Automation.Language.Parser]::ParseFile($script,[ref]$tokens,[ref]$errors)
 if ($errors.Count) { throw "Native PS5.1 parser refused $script" }
}
$root=Join-Path $env:RUNNER_TEMP ('portable-supervision-'+[Guid]::NewGuid().ToString('N'))
[void](New-Item -ItemType Directory -Path $root)
$fixtureDir=Join-Path $root 'fixture'
[void](New-Item -ItemType Directory -Path $fixtureDir)
Copy-Item -LiteralPath $runner,$observer,$profile,(Join-Path $bundle 'okur-ui.exe') -Destination $fixtureDir
$fixture=Join-Path $fixtureDir 'okur.exe'
$fixtureSource=Join-Path $PSScriptRoot 'ps51-supervised-process-fixture.rs'
& rustc "+$env:ALLALOUD_TOOLCHAIN" --edition 2021 --target aarch64-pc-windows-msvc -o $fixture $fixtureSource
if ($LASTEXITCODE -ne 0) { throw 'Native benign fixture compilation failed' }
$fixtureHash=(Get-FileHash -LiteralPath $fixture -Algorithm SHA256).Hash
if ($fixtureHash -eq $actualHash) { throw 'Benign fixture must differ from actual reader' }
$manifest.executable_sha256=$fixtureHash
$fixtureManifest=Join-Path $fixtureDir 'build-manifest.json'
$manifest | ConvertTo-Json -Depth 5 | Set-Content -Encoding UTF8 -LiteralPath $fixtureManifest
$fixtureRunner=Join-Path $fixtureDir 'run-prebuilt-native-reading.ps1'
$fixtureObserver=Join-Path $fixtureDir 'observe-native-reading.ps1'
$cases=[Collections.Generic.List[object]]::new()
$result=[ordered]@{source=$source;architecture='arm64';classification='benign-supervisor-controls-only';actual_reader_sha256=$actualHash;fixture_sha256=$fixtureHash;runner_sha256=$runnerHash;observer_sha256=$observerHash;profile_sha256=$manifest.profile_sha256;actual_reader_gate_refusal='not-tested';cases=$cases;ordinary_reader='not-run';release='HOLD'}
function Parameters([string]$Directory,[string]$ObserverDigest=$observerHash) {
 return @{ExpectedSource=$source;ExpectedExeSha256=$fixtureHash;ExpectedRunnerSha256=$runnerHash;ExpectedObserverSha256=$ObserverDigest;Architecture='arm64';Case='supervised-portable';Browser='none';EvidenceDirectory=$Directory;ExpectedUiSha256=$uiHash;AuthorizedTestSlot=$true}
}
function Assert-OwnExited([int]$Id) {
 # A remaining or reused PID is not evidence of retirement.
 if (Get-Process -Id $Id -ErrorAction SilentlyContinue) { throw 'Original benign process retirement not established' }
}
function Invoke-Benign([string]$Name,[string]$Mode,[string]$Expected,[string]$ObserverDigest=$observerHash) {
 $dir=Join-Path $root $Name
 $env:ALLALOUD_PS51_FIXTURE_MODE=$Mode
 $params=Parameters $dir $ObserverDigest
 $caught=$null
 $caseClock=[Diagnostics.Stopwatch]::StartNew()
 try { & $fixtureRunner @params } catch { $caught=$_.Exception.Message }
 $elapsed=$caseClock.ElapsedMilliseconds
 if ($Expected -ceq 'deadline' -and ($elapsed -lt 60000 -or $elapsed -gt 110000)) { throw 'Original bounded deadline not exercised' }
 if ($Expected -ceq 'pre-release' -and $elapsed -gt 55000) { throw 'Pre-release retirement outside bound' }
 $r=Get-Content -Raw -LiteralPath (Join-Path $dir 'run-manifest.json') | ConvertFrom-Json
 if ($r.executable_sha256 -ne $fixtureHash -or $r.case -cne 'supervised-portable') { throw 'Unexpected benign receipt identity' }
 if ($Expected -ceq 'normal') {
  if ($caught -or $r.native_protocol -cne 'passed-process-pending-independent-review' -or
      $r.job_containment -cne 'assigned-before-release' -or $r.job_active_before_release -ne 1 -or
      $r.job_drain -cne 'observed-empty' -or !$r.profile_unchanged -or $r.exit_code -ne 0 -or
      $r.independent_observer -cne 'original-exit-observed' -or !$r.supervisor_release_utc) { throw 'Benign normal completion unestablished' }
 } else {
  if (!$caught -or $r.native_protocol -ceq 'passed-process-pending-independent-review') { throw 'Benign failure accepted as normal completion' }
  if ($Expected -ceq 'pre-release' -and $r.supervisor_release_utc) { throw 'Failed pre-release case received admission' }
  if ($Expected -ceq 'crash' -and ($r.exit_code -ne 23 -or $r.job_emergency_retirement -cne 'observed-empty')) { throw 'Crash descendant containment unestablished' }
  if ($Expected -ceq 'deadline' -and (!$r.supervisor_release_utc -or $r.job_emergency_retirement -cne 'observed-empty' -and $r.job_drain -cne 'observed-empty')) { throw 'Bounded descendant retirement unestablished' }
 }
 $launchFile=Join-Path $dir 'launch-receipt.json'
 if (Test-Path -LiteralPath $launchFile) {
  $launch=Get-Content -Raw -LiteralPath $launchFile | ConvertFrom-Json
  Assert-OwnExited ([int]$launch.pid)
 }
 $originalPid=Join-Path $dir 'owned-original-pid.txt'
 if ($Name -ceq 'early-failure' -and !(Test-Path -LiteralPath $originalPid)) { throw 'Actual early-failure fixture not observed' }
 if (Test-Path -LiteralPath $originalPid) { Assert-OwnExited ([int](Get-Content -Raw -LiteralPath $originalPid)) }
 $desc=Join-Path $dir 'owned-descendant-pid.txt'
 if (Test-Path -LiteralPath $desc) { Assert-OwnExited ([int](Get-Content -Raw -LiteralPath $desc)) }
 if ($unrelated.HasExited) { throw 'Unrelated original benign process was disturbed' }
 $cases.Add(@{case=$Name;result='PASS';receipt=$r;elapsed_ms=$elapsed;failure=$caught;unrelated_alive=$true})
}
$unrelated=$null
$priorMode=$env:ALLALOUD_PS51_FIXTURE_MODE
try {
 # Actual reader: EOF before its private startup barrier; never release it.
 $info=[Diagnostics.ProcessStartInfo]::new()
 $info.FileName=$actual
 $info.Arguments='beta-start --supervised-test --settings refused-private-profile'
 $info.UseShellExecute=$false; $info.CreateNoWindow=$true
 $info.RedirectStandardInput=$true; $info.RedirectStandardOutput=$true; $info.RedirectStandardError=$true
 $negative=[Diagnostics.Process]::Start($info)
 try {
  $out=$negative.StandardOutput.ReadToEndAsync(); $err=$negative.StandardError.ReadToEndAsync()
  $negative.StandardInput.Close()
  if (!$negative.WaitForExit(5000) -or ![Threading.Tasks.Task]::WaitAll([Threading.Tasks.Task[]]@($out,$err),2000) -or
      $negative.ExitCode -ne 1 -or $err.Result -notmatch 'Supervised portable readiness or isolated profile refused' -or
      $out.Result -match 'ALLALOUD_PORTABLE_READY') { throw 'Actual reader negative barrier refused qualification' }
  $result.actual_reader_gate_refusal='passed'
 } finally {
  if (!$negative.HasExited) { $negative.Kill(); [void]$negative.WaitForExit(2000) }
  $negative.Dispose()
 }
 # One distinct owned stand-in remains outside all tested private jobs.
 $other=[Diagnostics.ProcessStartInfo]::new()
 $other.FileName=$fixture
 $other.Arguments='--benign-portable-unrelated'
 $other.UseShellExecute=$false; $other.CreateNoWindow=$true
 # This separate test-created sentinel lives longer than the bounded
 # cases. Its retained original process must remain alive throughout.
 $unrelated=[Diagnostics.Process]::Start($other)
 Invoke-Benign 'normal' 'portable-completion' 'normal'
 Invoke-Benign 'early-failure' 'portable-early-failure' 'pre-release'
 # Controlled observer refusal after original launch, before readiness.
 $original=[IO.File]::ReadAllText($observer)
 $needle=" " + '$result.phase=' + "'child-readiness'"
 if (!$original.Contains($needle)) { throw 'Exact observer refusal seam missing' }
 try {
  [IO.File]::WriteAllText($fixtureObserver,$original.Replace($needle,($needle+[Environment]::NewLine+" throw 'benign portable readiness refusal'")),[Text.UTF8Encoding]::new($false))
  $refusalHash=(Get-FileHash -LiteralPath $fixtureObserver -Algorithm SHA256).Hash
  $manifest.observer_sha256=$refusalHash
  $manifest | ConvertTo-Json -Depth 5 | Set-Content -Encoding UTF8 -LiteralPath $fixtureManifest
  Invoke-Benign 'blocked-pre-release' 'portable-completion' 'pre-release' $refusalHash
 } finally {
  Copy-Item -LiteralPath $observer -Destination $fixtureObserver -Force
  $manifest.observer_sha256=$observerHash
  $manifest | ConvertTo-Json -Depth 5 | Set-Content -Encoding UTF8 -LiteralPath $fixtureManifest
 }
 Invoke-Benign 'crash-residual' 'portable-crash-residual' 'crash'
 Invoke-Benign 'deadline' 'portable-deadline' 'deadline'
 # Supervisor loss is separately exercised on the same benign runner.
 $dir=Join-Path $root 'supervisor-loss'
 $env:ALLALOUD_PS51_FIXTURE_MODE='portable-supervisor-loss'
 $supervisorArgs='-NoProfile -NonInteractive -File "'+$fixtureRunner+'" -ExpectedSource '+$source+' -ExpectedExeSha256 '+$fixtureHash+' -ExpectedRunnerSha256 '+$runnerHash+' -ExpectedObserverSha256 '+$observerHash+' -Architecture arm64 -Case supervised-portable -Browser none -EvidenceDirectory "'+$dir+'" -ExpectedUiSha256 '+$uiHash+' -AuthorizedTestSlot'
 $start=[Diagnostics.ProcessStartInfo]::new()
 $start.FileName=Join-Path $PSHOME 'powershell.exe'
 $start.Arguments=$supervisorArgs; $start.UseShellExecute=$false; $start.CreateNoWindow=$true
 $supervisor=[Diagnostics.Process]::Start($start)
 $originalChild=$null; $descendant=$null
 try {
  $clock=[Diagnostics.Stopwatch]::StartNew()
  $descFile=Join-Path $dir 'owned-descendant-pid.txt'
  while (!(Test-Path -LiteralPath $descFile)) {
   if ($supervisor.HasExited -or $clock.ElapsedMilliseconds -ge 45000) { throw 'Benign supervisor loss fixture not ready' }
   Start-Sleep -Milliseconds 50
  }
  $launch=Get-Content -Raw -LiteralPath (Join-Path $dir 'launch-receipt.json') | ConvertFrom-Json
  $ready=Get-Content -Raw -LiteralPath (Join-Path $dir 'observer-ready.json') | ConvertFrom-Json
  $originalChild=[Diagnostics.Process]::GetProcessById([int]$launch.pid)
  $descendant=[Diagnostics.Process]::GetProcessById([int](Get-Content -Raw -LiteralPath $descFile))
  $childHandle=$originalChild.Handle; $descendantHandle=$descendant.Handle
  $parent=Get-CimInstance Win32_Process -Filter ('ProcessId='+$descendant.Id)
  if ($supervisor.HasExited -or $originalChild.HasExited -or $descendant.HasExited -or
      $childHandle -eq [IntPtr]::Zero -or $descendantHandle -eq [IntPtr]::Zero -or
      $launch.launcher_pid -ne $supervisor.Id -or $ready.pid -ne $originalChild.Id -or !$ready.retained_original_handle -or
      $originalChild.StartTime.ToUniversalTime().ToString('o') -cne $launch.creation_utc -or
      $originalChild.MainModule.FileName -ine $fixture -or $descendant.MainModule.FileName -ine $fixture -or
      $originalChild.SessionId -ne $supervisor.SessionId -or $descendant.SessionId -ne $supervisor.SessionId -or
      $parent.ParentProcessId -ne $originalChild.Id) { throw 'Original benign tree identity unavailable' }
  # Simulate loss of this test-created supervisor only. The existing
  # private job owns the benign child and descendant; no name-based cleanup.
  $loss=[Diagnostics.Stopwatch]::StartNew()
  $supervisor.Kill()
  if (!$supervisor.WaitForExit(2000) -or !$originalChild.WaitForExit(3000) -or !$descendant.WaitForExit(3000) -or
      $unrelated.HasExited) { throw 'Supervisor loss containment unestablished' }
  $finishPath=Join-Path $dir 'observer-finish.json'
  $finalClock=[Diagnostics.Stopwatch]::StartNew()
  while (!(Test-Path -LiteralPath $finishPath)) {
   if ($finalClock.ElapsedMilliseconds -ge 5000) { throw 'Independent benign observer finish missing' }
   Start-Sleep -Milliseconds 50
  }
  $finish=Get-Content -Raw -LiteralPath $finishPath | ConvertFrom-Json
  if ($finish.pid -ne $originalChild.Id -or $finish.creation_utc -cne $launch.creation_utc -or $finish.exit_code -ne $originalChild.ExitCode) { throw 'Independent benign loss observation mismatch' }
  $cases.Add(@{case='supervisor-loss';result='PASS';elapsed_ms=$loss.ElapsedMilliseconds;original_exit=$originalChild.ExitCode;descendant_exit=$descendant.ExitCode;unrelated_alive=$true;functional_completion=$false;observer=$finish})
 } finally {
  if (!$supervisor.HasExited) { $supervisor.Kill(); [void]$supervisor.WaitForExit(2000) }
  if ($null -ne $originalChild) { $originalChild.Dispose() }
  if ($null -ne $descendant) { $descendant.Dispose() }
  $supervisor.Dispose()
 }
 if ($cases.Count -ne 6) { throw 'Incomplete benign supervision case inventory' }
 $result.classification='benign-supervisor-controls-passed-pending-independent-review'
} finally {
 $env:ALLALOUD_PS51_FIXTURE_MODE=$priorMode
 if ($null -ne $unrelated) {
  if (!$unrelated.HasExited) { $unrelated.Kill(); [void]$unrelated.WaitForExit(2000) }
  $unrelated.Dispose()
 }
 $result | ConvertTo-Json -Depth 8 | Set-Content -Encoding UTF8 -LiteralPath $Receipt
}
