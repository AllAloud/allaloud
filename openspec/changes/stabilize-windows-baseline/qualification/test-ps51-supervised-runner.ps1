# Hosted native PS5.1 supervisor tests. Actual reader is only invoked with a refused gate.
param([ValidateSet('arm64','x64')][string]$Architecture,[string]$Bundle,[string]$Receipt)
$ErrorActionPreference='Stop'
if ($PSVersionTable.PSVersion.Major -ne 5 -or $PSVersionTable.PSVersion.Minor -ne 1) { throw 'Actual Windows PowerShell 5.1 required' }
# Exercise the same module-loaded environment as a real interactive console.
# An installed newer PSReadLine need not reproduce the old type collision.
Import-Module PSReadLine -ErrorAction Stop
$readline=Get-Module PSReadLine
if (!$readline) { throw 'PSReadLine regression environment unavailable' }
$unqualifiedAssembly=[Runtime.InteropServices.RuntimeInformation].Assembly.GetName().Name
$qualifiedAssembly=[System.Runtime.InteropServices.RuntimeInformation, mscorlib].Assembly.GetName().Name
if ($qualifiedAssembly -cne 'mscorlib') { throw 'Genuine framework architecture type unavailable' }
if ([System.Runtime.InteropServices.RuntimeInformation, mscorlib]::OSArchitecture.ToString().ToLowerInvariant() -ne $Architecture -or [System.Runtime.InteropServices.RuntimeInformation, mscorlib]::ProcessArchitecture.ToString().ToLowerInvariant() -ne $Architecture) { throw 'Native PS5.1 architecture required' }
if (![Environment]::UserInteractive -or [Diagnostics.Process]::GetCurrentProcess().SessionId -eq 0) { throw 'Hosted interactive session unavailable; do not infer compatibility' }
$source=(git rev-parse HEAD).Trim()
if ($LASTEXITCODE -ne 0 -or $source -cne $env:GITHUB_SHA) { throw 'Unexpected exact hosted source' }
$runner=Join-Path $PSScriptRoot 'run-prebuilt-native-reading.ps1'
$observer=Join-Path $PSScriptRoot 'observe-native-reading.ps1'
$observerHash=(Get-FileHash -Algorithm SHA256 -LiteralPath $observer).Hash
$runnerHash=(Get-FileHash -Algorithm SHA256 -LiteralPath $runner).Hash
$manifest=Get-Content -Raw -LiteralPath (Join-Path $Bundle 'build-manifest.json') | ConvertFrom-Json
$exeHash=(Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $Bundle 'okur.exe')).Hash
if ($manifest.source -cne $source -or $manifest.executable_sha256 -ne $exeHash -or $manifest.runner_sha256 -ne $runnerHash -or $manifest.observer_sha256 -ne $observerHash -or $manifest.architecture -cne $Architecture -or $manifest.browser -cne 'edge' -or $manifest.browser_native_tests -cne 'passed' -or $manifest.native_execution -cne 'not-run') { throw 'Exact Edge build artifact identity mismatch' }
$tokens=$null
$errors=$null
[void][System.Management.Automation.Language.Parser]::ParseFile($runner,[ref]$tokens,[ref]$errors)
if ($errors.Count -ne 0) { throw "PS5.1 syntax error: $errors" }
# The actual sealed binary must refuse an invalid readiness pipe
# BEFORE initializing browser, speech or system facilities.
$gateInfo=[Diagnostics.ProcessStartInfo]::new()
$gateInfo.FileName=Join-Path $Bundle 'okur.exe'
$settingsArguments='qualify-native-settings --render-endpoint --private-settings unused-private-fixture --profile-voice synthetic-token --profile-rate 0 --profile-volume 100'
$gateCases=@(
 @{arguments='qualify-native-reading --render-endpoint --edge --await-supervisor';refusal='Private reading supervisor readiness refused'},
 @{arguments=($settingsArguments+' --await-supervisor');refusal='Private settings supervisor readiness refused'},
 @{arguments=$settingsArguments;refusal='Private settings supervisor readiness refused'}
)
foreach ($gateCase in $gateCases) {
$gateInfo.Arguments=$gateCase.arguments
$gateInfo.UseShellExecute=$false
$gateInfo.CreateNoWindow=$true
$gateInfo.RedirectStandardInput=$true
$gateInfo.RedirectStandardOutput=$true
$gateInfo.RedirectStandardError=$true
$gate=[Diagnostics.Process]::Start($gateInfo)
try {
 $gateOut=$gate.StandardOutput.ReadToEndAsync()
 $gateErr=$gate.StandardError.ReadToEndAsync()
 if ($gateCase.arguments.EndsWith(' --await-supervisor')) { $gate.StandardInput.Write("refused"+[char]10) }
 $gate.StandardInput.Close()
 if (!$gate.WaitForExit(5000)) {
  $gate.Kill()
  if (!$gate.WaitForExit(2000)) { throw 'Invalid-gate child termination unestablished' }
  throw 'Actual executable did not refuse invalid readiness'
 }
 if (![Threading.Tasks.Task]::WaitAll([Threading.Tasks.Task[]]@($gateOut,$gateErr),2000) -or $gate.ExitCode -ne 1 -or $gateErr.Result -notmatch [regex]::Escape($gateCase.refusal)) { throw 'Actual executable gate refusal missing' }
} finally { $gate.Dispose() }
}
$root=Join-Path $env:RUNNER_TEMP ('ps51-runner-only-'+$Architecture)
[void](New-Item -ItemType Directory -Path $root)
$dummy=Join-Path $root 'dummy'
[void](New-Item -ItemType Directory -Path $dummy)
Copy-Item -LiteralPath $runner,$observer,(Join-Path $Bundle 'okur-ui.exe') -Destination $dummy
$uiHash=(Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $dummy 'okur-ui.exe')).Hash
if ($uiHash -ne $manifest.ui_executable_sha256) { throw 'Exact UI helper seal mismatch' }
$target=if ($Architecture -eq 'arm64') {'aarch64-pc-windows-msvc'} else {'x86_64-pc-windows-msvc'}
$toolchain="1.99.0-$target"
$helper=Join-Path $dummy 'okur.exe'
& rustc "+$toolchain" --edition 2021 --target $target -o $helper (Join-Path $PSScriptRoot 'ps51-supervised-process-fixture.rs')
if ($LASTEXITCODE -ne 0) { throw 'Synthetic process fixture compilation failed' }
$dummyHash=(Get-FileHash -Algorithm SHA256 -LiteralPath $helper).Hash
if ($dummyHash -eq $exeHash) { throw 'Fixture must not be actual reader' }
$manifest.executable_sha256=$dummyHash
$manifest.runner_sha256=$runnerHash
$manifest.observer_sha256=$observerHash
$manifest | Add-Member -NotePropertyName settings_only_qualification -NotePropertyValue 'supervised-modal-v1'
$manifest | ConvertTo-Json -Depth 6 | Set-Content -Encoding UTF8 -LiteralPath (Join-Path $dummy 'build-manifest.json')
$mockRunner=Join-Path $dummy 'run-prebuilt-native-reading.ps1'
$results=@()
$originalTemp=$env:TEMP
$originalTmp=$env:TMP
function Invoke-Case([string]$Name,[string]$Case,[string]$Mode,[string]$Expected,[string]$Hash=$dummyHash,[bool]$Authorized=$true,[string]$RequestedArchitecture=$Architecture,[string]$ObserverDigest=$observerHash,[string]$UiDigest=$uiHash) {
 $dir=Join-Path $root $Name
 $env:ALLALOUD_PS51_FIXTURE_MODE=$Mode
 $caught=$null
 $parameters=@{ExpectedSource=$source;ExpectedExeSha256=$Hash;ExpectedRunnerSha256=$runnerHash;ExpectedObserverSha256=$ObserverDigest;Architecture=$RequestedArchitecture;Case=$Case;Browser='edge';EvidenceDirectory=$dir;AuthorizedTestSlot=$Authorized}
 if ($Mode -in @('selected','preview','selected-custom','preview-restart','wrong-restart-digest','invalid-rate','invalid-volume','settings-only','settings-only-restart','settings-no-marker','settings-pre-modal-deadline','settings-modal-deadline','settings-cross-case')) { $parameters.NaturalVoiceId='HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Speech\Voices\TokenEnums\NaturalVoiceEnumerator\MicrosoftWindows.Voice.en-US.Aria.2' }
 if ($Case -in @('preview','settings-only')) { $parameters.ExpectedUiSha256=$UiDigest }
 if ($Mode -in @('selected-custom','preview-restart','settings-only-restart')) { $parameters.ProfileRate=-2; $parameters.ProfileVolume=73 }
 if ($Mode -eq 'invalid-rate') { $parameters.ProfileRate=-11 }
 if ($Mode -eq 'invalid-volume') { $parameters.ProfileVolume=101 }
 if ($Mode -eq 'profile-without-voice') { $parameters.ProfileRate=1 }
 if ($Mode -in @('preview-restart','wrong-restart-digest','settings-only-restart','settings-cross-case')) {
  $priorName=if ($Mode -ceq 'settings-only-restart') {'settings-only'} else {'preview-helper'}
  $parameters.PreviousPreviewEvidence=Join-Path $root $priorName
  $saved=Join-Path $parameters.PreviousPreviewEvidence 'preview-settings/settings.toml'
  $parameters.ExpectedSavedProfileSha256=if ($Mode -eq 'wrong-restart-digest') { '0'*64 } else { (Get-FileHash -Algorithm SHA256 -LiteralPath $saved).Hash }
 }
 if ($Mode -eq 'pending-wrong-foreground-test') {
  $parameters.AuthorizeGuestForegroundCheck=$true
  $parameters.ExpectedUiSha256=$uiHash
  $parameters.ExpectedForegroundTestSha256='0'*64
 }
 try { & $mockRunner @parameters } catch { $caught=$_.Exception.Message }
 if ($env:TEMP -ne $originalTemp -or $env:TMP -ne $originalTmp) { throw "$Name did not restore process environment" }
 if ($Expected -eq 'prelaunch-refused') {
  if (!$caught -or (Test-Path -LiteralPath $dir)) { throw "$Name was not refused before launch" }
  if ($Name -eq 'pending-foreground-not-authorized' -and $caught -cne 'Explicit exact guest foreground qualification required') { throw "Pending foreground refusal occurred at wrong boundary: $caught" }
  if ($Name -eq 'pending-wrong-foreground-test') {
   $wanted=if ($Architecture -eq 'arm64') {'Exact guest foreground test identity mismatch'} else {'Explicit exact guest foreground qualification required'}
   if ($caught -cne $wanted) { throw "Wrong pending diagnostic refusal boundary: $caught" }
  }
  if ($Name -eq 'wrong-architecture' -and $caught -cne 'Native Windows and PowerShell architecture required') { throw "Wrong-architecture refusal occurred at the wrong boundary: $caught" }
 } else {
  $r=Get-Content -Raw -LiteralPath (Join-Path $dir 'run-manifest.json') | ConvertFrom-Json
  if ($r.native_protocol -cne $Expected -or $r.case -cne $Case -or $r.browser -cne 'edge' -or $r.executable_sha256 -ne $dummyHash) {
   Write-Host "Exact caught error: $caught"
   Write-Host ($r | ConvertTo-Json -Depth 6)
   foreach ($log in @('stdout.txt','stderr.txt','observer-phases.txt')) {
    $path=Join-Path $dir $log
    if (Test-Path -LiteralPath $path) { Write-Host "$log"; Get-Content -LiteralPath $path | Write-Host }
   }
   throw "$Name unexpected evidence: $($r.native_protocol)"
  }
  if (($Expected -eq 'passed-process-pending-independent-review') -eq [bool]$caught) { throw "$Name unexpected exit classification" }
  if ($Mode -ceq 'settings-no-marker') {
   if (!$caught -or (Test-Path -LiteralPath (Join-Path $dir 'settings-modal-ready.json'))) { throw 'Missing real modal marker was accepted' }
   $f=Get-Content -Raw -LiteralPath (Join-Path $dir 'observer-finish.json') | ConvertFrom-Json
   if ($f.error -notmatch 'DialogShown never independently observed') { throw 'Wrong missing modal refusal boundary' }
   return [pscustomobject]@{case=$Name;result='PASS';expected=$Expected}
  }
  if ($Mode -in @('settings-pre-modal-deadline','settings-modal-deadline')) {
   if (!$caught) { throw 'Expired settings slot was accepted' }
   $modalPath=Join-Path $dir 'settings-modal-ready.json'
   if ($Mode -ceq 'settings-pre-modal-deadline') {
    if (Test-Path -LiteralPath $modalPath) { throw 'Unshown modal received an extension' }
   } else {
    $modal=Get-Content -Raw -LiteralPath $modalPath | ConvertFrom-Json
    $duration=([DateTimeOffset]::Parse($r.end_utc)-[DateTimeOffset]::Parse($r.start_utc)).TotalMilliseconds
    if ($modal.deadline_slot_ms -ne ($modal.slot_elapsed_ms+300000) -or $duration -lt 300000 -or $duration -gt 410000) { throw 'Real extended modal deadline not exercised' }
   }
   foreach ($receiptName in @('launch-receipt.json','ui-launch.json')) {
    $owned=Get-Content -Raw -LiteralPath (Join-Path $dir $receiptName) | ConvertFrom-Json
    if (Get-Process -Id $owned.pid -ErrorAction SilentlyContinue) { throw 'Original deadline process remains or PID reused; not a pass' }
   }
   return [pscustomobject]@{case=$Name;result='PASS';expected=$Expected}
  }
  if ($Expected -ceq 'observer-preflight-unestablished') {
   if (!$caught -or $r.supervisor_release_utc -or (Test-Path -LiteralPath (Join-Path $dir 'launch-receipt.json'))) { throw 'Child launched or released without independent preflight' }
   return [pscustomobject]@{case=$Name;result='PASS';expected=$Expected}
  }
  $preflight=Get-Content -Raw -LiteralPath (Join-Path $dir 'observer-preflight.json') | ConvertFrom-Json
  if ($r.observer_preflight -cne 'passed' -or !$preflight.retained_launcher_handle -or $r.observer_preflight_elapsed_ms -ge 30000) { throw 'Independent launcher preflight evidence missing' }
  $phases=Get-Content -Raw -LiteralPath (Join-Path $dir 'observer-phases.txt')
  if ($phases -notmatch 'artifact-digests-verified' -or $phases -notmatch 'observer-parent-verified' -or $phases -notmatch 'preflight-published') { throw 'Independent preflight phase evidence missing' }
  if (!(Test-Path -LiteralPath (Join-Path $dir 'stdout.txt')) -or !(Test-Path -LiteralPath (Join-Path $dir 'stderr.txt'))) { throw "$Name redirected logs absent" }
  if ($Mode -in @('failure','crash-residual') -and $r.exit_code -ne 23) { throw 'Nonzero exit was not retained' }
  if ($Expected -ne 'observer-readiness-unestablished' -and $Mode -ne 'deadline' -and $Mode -notin @('failure','crash-residual') -and ($null -eq $r.exit_code -or $r.exit_code -ne 0)) { throw 'Successful child exit was not retained' }
  $launch=Get-Content -Raw -LiteralPath (Join-Path $dir 'launch-receipt.json') | ConvertFrom-Json
  if ($launch.pid -le 0 -or $launch.exe_sha256 -ne $dummyHash -or !$launch.creation_utc -or $launch.launcher_session -ne [Diagnostics.Process]::GetCurrentProcess().SessionId) { throw 'Original process launch receipt missing' }
  if ($r.log_drain -ne 'passed') { throw 'Original child logs did not drain' }
  if ($r.job_containment -cne 'assigned-before-release' -or $r.job_active_before_release -ne 1) { throw 'Exact original private job admission missing' }
  if ($Mode -ceq 'crash-residual') {
   $descendant=[int](Get-Content -Raw -LiteralPath (Join-Path $dir 'owned-descendant-pid.txt'))
   if ($r.job_active_after_reader_exit -lt 1 -or $r.job_emergency_retirement -cne 'observed-empty' -or (Get-Process -Id $descendant -ErrorAction SilentlyContinue)) { throw 'Benign orphan process retirement unestablished' }
  } elseif ($Expected -ceq 'passed-process-pending-independent-review' -and ($r.job_drain -cne 'observed-empty' -or $r.job_active_after_reader_exit -ne 0 -or $r.job_emergency_retirement)) { throw 'Successful native job drain not independently observed' }
  if ($Mode -ceq 'sqlite-scratch' -and ($r.fixture_scratch_cleanup -cne 'sqlite-family-retired' -or @(Get-ChildItem -LiteralPath (Join-Path $dir 'fixture-temp') -Force).Count -ne 0)) { throw 'Private SQLite family retirement missing' }
  if ($Mode -ceq 'invalid-sqlite-scratch' -and @(Get-ChildItem -LiteralPath (Join-Path $dir 'fixture-temp') -Force).Count -ne 4) { throw 'Invalid private family was partially removed' }
  if ($Mode -ceq 'residual' -and !(Test-Path -LiteralPath (Join-Path $dir 'fixture-temp/owned-marker'))) { throw 'Unknown residual was removed' }
  $out=Get-Content -Raw -LiteralPath (Join-Path $dir 'stdout.txt')
  if ($Expected -ceq 'observer-readiness-unestablished') {
   if ($r.supervisor_release_utc -or $out -match 'benign supervisor released original child') { throw 'Original child was released without an observer' }
  } elseif ($Mode -ne 'deadline') {
   if ($r.independent_observer -cne 'original-exit-observed' -or !$r.supervisor_release_utc -or $out -notmatch 'benign supervisor released original child') { throw 'Independent original process evidence missing' }
   if ($Mode -ceq 'selected' -and $r.selected_natural_voice -cne 'HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Speech\Voices\TokenEnums\NaturalVoiceEnumerator\MicrosoftWindows.Voice.en-US.Aria.2') { throw 'Exact selected-profile argument missing' }
  }

  if ($Mode -in @('selected-custom','preview-restart')) {
   if ($r.selected_rate -ne -2 -or $r.selected_volume -ne 73) { throw 'Exact selected rate/volume receipt absent' }
  }
  if ($Mode -eq 'preview-restart') {
   $copy=(Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $dir 'initial-private-settings.toml')).Hash
   if ($copy -ne $parameters.ExpectedSavedProfileSha256 -or $r.restart_saved_profile_sha256 -ne $copy) { throw 'Exact original saved private bytes not used on restart' }
  }
  if ($Case -in @('preview','settings-only') -and ($r.ui_cleanup -cne 'original-clean-exit-observed' -or $out -notmatch 'benign original UI helper observed and cleanly exited')) { throw 'Benign exact UI custody/exit evidence missing' }
  if ($Case -ceq 'settings-only') {
   $modal=Get-Content -Raw -LiteralPath (Join-Path $dir 'settings-modal-ready.json') | ConvertFrom-Json
   if ($r.modal_deadline_slot_ms -ne ($modal.slot_elapsed_ms+300000) -or $r.modal_deadline_slot_ms -gt 390000 -or $modal.slot_elapsed_ms -ge 90000) { throw 'Settings-only bounded modal receipt mismatch' }
   if ($Mode -ceq 'settings-only' -and ([DateTimeOffset]::Parse($r.end_utc)-[DateTimeOffset]::Parse($r.start_utc)).TotalSeconds -lt 90) { throw 'Longer modal slot was not exercised' }
   if ($Mode -ceq 'settings-only-restart' -and (Get-FileHash -LiteralPath (Join-Path $dir 'initial-private-settings.toml')).Hash -ne $parameters.ExpectedSavedProfileSha256) { throw 'Settings-only exact restart copy missing' }
  }
  if ($Mode -eq 'deadline' -and (Get-Process -Id $launch.pid -ErrorAction SilentlyContinue)) { throw 'Original benign deadline process remains (or PID reused; not a pass)' }
 }
 return [pscustomobject]@{case=$Name;result='PASS';expected=$Expected}
}
$results+=Invoke-Case 'completion' 'completion' 'completion' 'passed-process-pending-independent-review'
$results+=Invoke-Case 'selected-natural' 'completion' 'selected' 'passed-process-pending-independent-review'
$results+=Invoke-Case 'preview-helper' 'preview' 'preview' 'passed-process-pending-independent-review'
# This is a benign persistence-copy control only, not actual application
# settings persistence. Change only the earlier disposable fixture.
$saved=Join-Path $root 'preview-helper/preview-settings/settings.toml'
$originalSaved=[IO.File]::ReadAllText($saved)
$updated=$originalSaved.Replace('rate = 0','rate = -2').Replace('volume = 100','volume = 73')
if ($updated -ceq $originalSaved) { throw 'Benign restart fixture did not change' }
[IO.File]::WriteAllText($saved,$updated,[Text.UTF8Encoding]::new($false))
$results+=Invoke-Case 'selected-custom' 'completion' 'selected-custom' 'passed-process-pending-independent-review'
$results+=Invoke-Case 'preview-restart' 'preview' 'preview-restart' 'passed-process-pending-independent-review'
$results+=Invoke-Case 'wrong-restart-digest' 'preview' 'wrong-restart-digest' 'prelaunch-refused'
$results+=Invoke-Case 'profile-without-voice' 'completion' 'profile-without-voice' 'prelaunch-refused'
$results+=Invoke-Case 'invalid-rate' 'completion' 'invalid-rate' 'prelaunch-refused'
$results+=Invoke-Case 'invalid-volume' 'completion' 'invalid-volume' 'prelaunch-refused'
$results+=Invoke-Case 'wrong-ui-digest' 'preview' 'preview' 'prelaunch-refused' $dummyHash $true $Architecture $observerHash ('0'*64)
$results+=Invoke-Case 'settings-only' 'settings-only' 'settings-only' 'passed-process-pending-independent-review'
$settingsSaved=Join-Path $root 'settings-only/preview-settings/settings.toml'
$settingsUpdated=[IO.File]::ReadAllText($settingsSaved).Replace('rate = 0','rate = -2').Replace('volume = 100','volume = 73')
[IO.File]::WriteAllText($settingsSaved,$settingsUpdated,[Text.UTF8Encoding]::new($false))
$results+=Invoke-Case 'settings-only-restart' 'settings-only' 'settings-only-restart' 'passed-process-pending-independent-review'
$results+=Invoke-Case 'settings-cross-case' 'settings-only' 'settings-cross-case' 'prelaunch-refused'
$results+=Invoke-Case 'settings-no-voice' 'settings-only' 'completion' 'prelaunch-refused'
$results+=Invoke-Case 'settings-wrong-ui' 'settings-only' 'settings-only' 'prelaunch-refused' $dummyHash $true $Architecture $observerHash ('0'*64)
$results+=Invoke-Case 'settings-no-marker' 'settings-only' 'settings-no-marker' 'failed-or-blocked'
$results+=Invoke-Case 'settings-pre-modal-deadline' 'settings-only' 'settings-pre-modal-deadline' 'deadline-unestablished-drain'
$results+=Invoke-Case 'settings-modal-deadline' 'settings-only' 'settings-modal-deadline' 'deadline-unestablished-drain'
$results+=Invoke-Case 'interruption' 'interruption' 'interruption' 'passed-process-pending-independent-review'
$results+=Invoke-Case 'nonzero' 'completion' 'failure' 'failed-or-blocked'
$results+=Invoke-Case 'crash-residual' 'completion' 'crash-residual' 'fixture-process-drain-unestablished'
$results+=Invoke-Case 'residual' 'completion' 'residual' 'fixture-cleanup-unestablished'
$results+=Invoke-Case 'sqlite-scratch' 'completion' 'sqlite-scratch' 'passed-process-pending-independent-review'
$results+=Invoke-Case 'invalid-sqlite-scratch' 'completion' 'invalid-sqlite-scratch' 'fixture-cleanup-unestablished'
$results+=Invoke-Case 'wrong-digest' 'completion' 'completion' 'prelaunch-refused' ('0'*64)
$wrongArchitecture=if ($Architecture -eq 'arm64') {'x64'} else {'arm64'}
$results+=Invoke-Case 'wrong-architecture' 'completion' 'completion' 'prelaunch-refused' $dummyHash $true $wrongArchitecture
$results+=Invoke-Case 'unauthorized' 'completion' 'completion' 'prelaunch-refused' $dummyHash $false
# Bounded benign process exercises the original 90s guard and actual owned-process kill.
$results+=Invoke-Case 'deadline' 'completion' 'deadline' 'deadline-unestablished-drain'
$results+=Invoke-Case 'wrong-observer-digest' 'completion' 'completion' 'prelaunch-refused' $dummyHash $true $Architecture ('0'*64)
# Separate benign negative control: a sealed observer stub refuses before
# readiness. The original child must never receive the release marker.
$dummyObserver=Join-Path $dummy 'observe-native-reading.ps1'
try {
 Set-Content -LiteralPath $dummyObserver -Encoding UTF8 -Value 'exit 17'
 $refusalHash=(Get-FileHash -Algorithm SHA256 -LiteralPath $dummyObserver).Hash
 $manifest.observer_sha256=$refusalHash
 $manifest | ConvertTo-Json -Depth 6 | Set-Content -Encoding UTF8 -LiteralPath (Join-Path $dummy 'build-manifest.json')
 $results+=Invoke-Case 'observer-preflight-refusal' 'completion' 'completion' 'observer-preflight-unestablished' $dummyHash $true $Architecture $refusalHash
 # The benign-only negative retains real launcher preflight, then
 # refuses after receipt of its child identity, before any ready file.
 $observerText=Get-Content -Raw -LiteralPath $observer
 $needle=" " + '$result.phase=' + "'child-readiness'"
 if (!$observerText.Contains($needle)) { throw 'Exact benign refusal point missing' }
 $observerText=$observerText.Replace($needle,($needle+[Environment]::NewLine+" throw 'controlled original child readiness refusal'"))
 Set-Content -LiteralPath $dummyObserver -Encoding UTF8 -Value $observerText
 $refusalHash=(Get-FileHash -Algorithm SHA256 -LiteralPath $dummyObserver).Hash
 $manifest.observer_sha256=$refusalHash
 $manifest | ConvertTo-Json -Depth 6 | Set-Content -Encoding UTF8 -LiteralPath (Join-Path $dummy 'build-manifest.json')
 $results+=Invoke-Case 'observer-refusal' 'completion' 'completion' 'observer-readiness-unestablished' $dummyHash $true $Architecture $refusalHash
} finally {
 Copy-Item -LiteralPath $observer -Destination $dummyObserver -Force
 $manifest.observer_sha256=$observerHash
 $manifest | ConvertTo-Json -Depth 6 | Set-Content -Encoding UTF8 -LiteralPath (Join-Path $dummy 'build-manifest.json')
}

# Negative controls only: never open a real dialog or release a reader.
# This pending contract is only meaningful on ARM64; x64 also refuses.
$manifest | Add-Member -NotePropertyName foreground_qualification -NotePropertyValue 'guest-required-v1'
$manifest | Add-Member -NotePropertyName foreground_test_sha256 -NotePropertyValue ('1'*64)
$manifest | ConvertTo-Json -Depth 6 | Set-Content -Encoding UTF8 -LiteralPath (Join-Path $dummy 'build-manifest.json')
$results+=Invoke-Case 'pending-foreground-not-authorized' 'completion' 'completion' 'prelaunch-refused'
$results+=Invoke-Case 'pending-wrong-foreground-test' 'completion' 'pending-wrong-foreground-test' 'prelaunch-refused'
$manifest.PSObject.Properties.Remove('foreground_qualification')
$manifest.PSObject.Properties.Remove('foreground_test_sha256')
$manifest | ConvertTo-Json -Depth 6 | Set-Content -Encoding UTF8 -LiteralPath (Join-Path $dummy 'build-manifest.json')
$env:ALLALOUD_PS51_FIXTURE_MODE=$null
[ordered]@{classification='PS5.1 supervised benign child and actual idle UI helper; actual reader gate refused before native work';actual_executable_gate_refusal='passed';observer_sha256=$observerHash;source=$source;sealed_exe_sha256=$exeHash;runner_sha256=$runnerHash;browser='edge';fixture_sha256=$dummyHash;architecture=$Architecture;ps_version=$PSVersionTable.PSVersion.ToString();interactive=$true;psreadline_version=$readline.Version.ToString();unqualified_runtime_assembly=$unqualifiedAssembly;qualified_runtime_assembly=$qualifiedAssembly;cases=$results} | ConvertTo-Json -Depth 6 | Set-Content -Encoding UTF8 -LiteralPath $Receipt
Get-Content -LiteralPath $Receipt
