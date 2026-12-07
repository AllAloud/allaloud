# Hosted Windows PowerShell 5.1 compatibility only. Never runs actual reader.
param([ValidateSet('arm64','x64')][string]$Architecture,[string]$Bundle,[string]$Receipt)
$ErrorActionPreference='Stop'
if ($PSVersionTable.PSVersion.Major -ne 5 -or $PSVersionTable.PSVersion.Minor -ne 1) { throw 'Actual Windows PowerShell 5.1 required' }
if ([Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString().ToLowerInvariant() -ne $Architecture -or [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture.ToString().ToLowerInvariant() -ne $Architecture) { throw 'Native PS5.1 architecture required' }
if (![Environment]::UserInteractive -or [Diagnostics.Process]::GetCurrentProcess().SessionId -eq 0) { throw 'Hosted interactive session unavailable; do not infer compatibility' }
$source='8490956f1f1e320c27df098b3ebcaa6ee257a58c'
$originalRunnerHash='2a7127eb792dfc3ab5106f757007124de2c5298dd95380174093500c37502a72'
$exeHash=if ($Architecture -eq 'arm64') {'c6b32fcc5fb0b45b5637d38fae2959b98fe9f0f0d7b71e541db4839ee79366a1'} else {'494f6f82c022aeb4b00c5e02978cb3e7ade23a856ba1a799463b681e64403df1'}
$originalRunner=Join-Path $Bundle 'run-prebuilt-native-reading.ps1'
$runner=Join-Path $PSScriptRoot 'run-prebuilt-native-reading.ps1'
$runnerHash=(Get-FileHash -Algorithm SHA256 -LiteralPath $runner).Hash
$manifest=Get-Content -Raw -LiteralPath (Join-Path $Bundle 'build-manifest.json') | ConvertFrom-Json
if ((Get-FileHash -Algorithm SHA256 -LiteralPath $originalRunner).Hash -ne $originalRunnerHash -or (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $Bundle 'okur.exe')).Hash -ne $exeHash -or $manifest.source -cne $source) { throw 'Exact sealed artifact identity mismatch' }
$tokens=$null
$errors=$null
[void][System.Management.Automation.Language.Parser]::ParseFile($runner,[ref]$tokens,[ref]$errors)
if ($errors.Count -ne 0) { throw "PS5.1 syntax error: $errors" }
$root=Join-Path $env:RUNNER_TEMP ('ps51-runner-only-'+$Architecture)
[void](New-Item -ItemType Directory -Path $root)
$dummy=Join-Path $root 'dummy'
[void](New-Item -ItemType Directory -Path $dummy)
Copy-Item -LiteralPath $runner -Destination $dummy
$target=if ($Architecture -eq 'arm64') {'aarch64-pc-windows-msvc'} else {'x86_64-pc-windows-msvc'}
$toolchain="1.99.0-$target"
$helper=Join-Path $dummy 'okur.exe'
& rustc "+$toolchain" --edition 2021 --target $target -o $helper (Join-Path $PSScriptRoot 'ps51-owned-process-fixture.rs')
if ($LASTEXITCODE -ne 0) { throw 'Synthetic process fixture compilation failed' }
$dummyHash=(Get-FileHash -Algorithm SHA256 -LiteralPath $helper).Hash
if ($dummyHash -eq $exeHash) { throw 'Fixture must not be actual reader' }
$manifest.executable_sha256=$dummyHash
$manifest.runner_sha256=$runnerHash
$manifest | ConvertTo-Json -Depth 6 | Set-Content -Encoding UTF8 -LiteralPath (Join-Path $dummy 'build-manifest.json')
$mockRunner=Join-Path $dummy 'run-prebuilt-native-reading.ps1'
$results=@()
$originalTemp=$env:TEMP
$originalTmp=$env:TMP
function Invoke-Case([string]$Name,[string]$Case,[string]$Mode,[string]$Expected,[string]$Hash=$dummyHash,[bool]$Authorized=$true) {
 $dir=Join-Path $root $Name
 $env:ALLALOUD_PS51_FIXTURE_MODE=$Mode
 $caught=$null
 try { & $mockRunner -ExpectedSource $source -ExpectedExeSha256 $Hash -ExpectedRunnerSha256 $runnerHash -Architecture $Architecture -Case $Case -EvidenceDirectory $dir -AuthorizedTestSlot:$Authorized } catch { $caught=$_.Exception.Message }
 if ($env:TEMP -ne $originalTemp -or $env:TMP -ne $originalTmp) { throw "$Name did not restore process environment" }
 if ($Expected -eq 'prelaunch-refused') {
  if (!$caught -or (Test-Path -LiteralPath $dir)) { throw "$Name was not refused before launch" }
 } else {
  $r=Get-Content -Raw -LiteralPath (Join-Path $dir 'run-manifest.json') | ConvertFrom-Json
  if ($r.native_protocol -cne $Expected -or $r.case -cne $Case -or $r.executable_sha256 -ne $dummyHash) {
   Write-Host "Exact caught error: $caught"
   Write-Host ($r | ConvertTo-Json -Depth 6)
   foreach ($log in @('stdout.txt','stderr.txt')) {
    $path=Join-Path $dir $log
    if (Test-Path -LiteralPath $path) { Write-Host "$log"; Get-Content -LiteralPath $path | Write-Host }
   }
   throw "$Name unexpected evidence: $($r.native_protocol)"
  }
  if (($Expected -eq 'passed-process-pending-independent-review') -eq [bool]$caught) { throw "$Name unexpected exit classification" }
  if (!(Test-Path -LiteralPath (Join-Path $dir 'stdout.txt')) -or !(Test-Path -LiteralPath (Join-Path $dir 'stderr.txt'))) { throw "$Name redirected logs absent" }
  if ($Mode -eq 'failure' -and $r.exit_code -ne 23) { throw 'Nonzero exit was not retained' }
  if ($Mode -ne 'deadline' -and $Mode -ne 'failure' -and ($null -eq $r.exit_code -or $r.exit_code -ne 0)) { throw 'Successful child exit was not retained' }
  $launch=Get-Content -Raw -LiteralPath (Join-Path $dir 'launch-receipt.json') | ConvertFrom-Json
  if ($launch.pid -le 0 -or $launch.exe_sha256 -ne $dummyHash -or !$launch.creation_utc -or $launch.launcher_session -ne [Diagnostics.Process]::GetCurrentProcess().SessionId) { throw 'Original process launch receipt missing' }
  if ($r.log_drain -ne 'passed') { throw 'Original child logs did not drain' }
  if ($Mode -eq 'deadline' -and (Get-Process -Id $launch.pid -ErrorAction SilentlyContinue)) { throw 'Original benign deadline process remains (or PID reused; not a pass)' }
 }
 return [pscustomobject]@{case=$Name;result='PASS';expected=$Expected}
}
$results+=Invoke-Case 'completion' 'completion' 'completion' 'passed-process-pending-independent-review'
$results+=Invoke-Case 'interruption' 'interruption' 'interruption' 'passed-process-pending-independent-review'
$results+=Invoke-Case 'nonzero' 'completion' 'failure' 'failed-or-blocked'
$results+=Invoke-Case 'residual' 'completion' 'residual' 'fixture-cleanup-unestablished'
$results+=Invoke-Case 'wrong-digest' 'completion' 'completion' 'prelaunch-refused' ('0'*64)
$results+=Invoke-Case 'unauthorized' 'completion' 'completion' 'prelaunch-refused' $dummyHash $false
# Bounded benign process exercises the original 90s guard and actual owned-process kill.
$results+=Invoke-Case 'deadline' 'completion' 'deadline' 'deadline-unestablished-drain'
$env:ALLALOUD_PS51_FIXTURE_MODE=$null
[ordered]@{classification='PS5.1 wrapper only; actual reader never executed';source=$source;sealed_exe_sha256=$exeHash;runner_sha256=$runnerHash;original_runner_sha256=$originalRunnerHash;fixture_sha256=$dummyHash;architecture=$Architecture;ps_version=$PSVersionTable.PSVersion.ToString();interactive=$true;cases=$results} | ConvertTo-Json -Depth 6 | Set-Content -Encoding UTF8 -LiteralPath $Receipt
Get-Content -LiteralPath $Receipt
