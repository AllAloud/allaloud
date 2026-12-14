# Independent current-user observer for the sealed synthetic reader only.
# The only termination target is the exact original private child, retained
# before the launcher releases its anonymous stdin gate.
[CmdletBinding()]
param(
 [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{40}$')][string]$ExpectedSource,
 [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedExeSha256,
 [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedObserverSha256,
 [Parameter(Mandatory)][ValidateSet('x64','arm64')][string]$Architecture,
 [Parameter(Mandatory)][string]$EvidenceDirectory
)
$ErrorActionPreference='Stop'
if ($PSVersionTable.PSVersion.Major -ne 5 -or $PSVersionTable.PSVersion.Minor -ne 1) { throw 'Native Windows PowerShell 5.1 required' }
if ([System.Runtime.InteropServices.RuntimeInformation, mscorlib]::OSArchitecture.ToString().ToLowerInvariant() -ne $Architecture -or [System.Runtime.InteropServices.RuntimeInformation, mscorlib]::ProcessArchitecture.ToString().ToLowerInvariant() -ne $Architecture) { throw 'Observer architecture mismatch' }
$evidence=[IO.Path]::GetFullPath($EvidenceDirectory)
$directory=Get-Item -LiteralPath $evidence
if (!$directory.PSIsContainer -or ($directory.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Private evidence directory unavailable' }
# Fixed, non-content phase diagnostics are retained even if the original
# preflight expires before a final observer receipt can be published.
$phaseClock=[Diagnostics.Stopwatch]::StartNew()
$phasePath=Join-Path $evidence 'observer-phases.txt'
function Record-ObserverPhase([string]$Phase) {
 $line=('{0} {1} {2}' -f [DateTimeOffset]::UtcNow.ToString('o'),$phaseClock.ElapsedMilliseconds,$Phase)+[Environment]::NewLine
 [IO.File]::AppendAllText($phasePath,$line,[Text.UTF8Encoding]::new($false))
}
Record-ObserverPhase 'script-enter-architecture-and-directory-verified'
$exe=Join-Path $PSScriptRoot 'okur.exe'
$runner=Join-Path $PSScriptRoot 'run-prebuilt-native-reading.ps1'
$m=Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'build-manifest.json') | ConvertFrom-Json
if ($m.source -cne $ExpectedSource -or $m.architecture -cne $Architecture -or $m.executable_sha256 -ne $ExpectedExeSha256 -or $m.observer_sha256 -ne $ExpectedObserverSha256 -or (Get-FileHash -Algorithm SHA256 -LiteralPath $exe).Hash -ne $ExpectedExeSha256 -or (Get-FileHash -Algorithm SHA256 -LiteralPath $PSCommandPath).Hash -ne $ExpectedObserverSha256 -or (Get-FileHash -Algorithm SHA256 -LiteralPath $runner).Hash -ne $m.runner_sha256) { throw 'Observer artifact identity mismatch' }
Record-ObserverPhase 'artifact-digests-verified'
function Publish-PrivateReceipt($Value,[string]$Name) {
 $path=Join-Path $evidence $Name
 $partial=$path+'.partial'
 $stream=[IO.File]::Open($partial,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
 try {
  $bytes=[Text.Encoding]::UTF8.GetBytes(($Value | ConvertTo-Json -Depth 4 -Compress))
  $stream.Write($bytes,0,$bytes.Length)
 } finally { $stream.Dispose() }
 [IO.File]::Move($partial,$path)
}
$child=$null
$launcher=$null
$self=$null
$ui=$null
$result=[ordered]@{status='refused';forced=$false;observer_pid=$PID}
try {
 # Cold PowerShell/CIM initialization before the native child exists.
 $intentPath=Join-Path $evidence 'launch-intent.json'
 $intentFile=Get-Item -LiteralPath $intentPath
 if (($intentFile.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $intentFile.Length -gt 16384) { throw 'Invalid launch intent' }
 $intent=Get-Content -Raw -LiteralPath $intentPath | ConvertFrom-Json
 if ($intent.launcher_pid -le 0 -or $intent.launcher_pid -eq $PID -or $intent.image_path -cne $exe -or $intent.exe_sha256 -ne $ExpectedExeSha256 -or $intent.source -cne $ExpectedSource -or $intent.observer_sha256 -ne $ExpectedObserverSha256) { throw 'Original launch intent mismatch' }
 $self=[Diagnostics.Process]::GetCurrentProcess()
 $launcher=Get-Process -Id ([int]$intent.launcher_pid) -ErrorAction Stop
 $launcherHandle=$launcher.Handle
 if ($launcherHandle -eq [IntPtr]::Zero -or $launcher.HasExited -or $self.SessionId -eq 0 -or $launcher.SessionId -ne $self.SessionId -or $intent.launcher_session -ne $self.SessionId -or $launcher.StartTime.ToUniversalTime().ToString('o') -cne $intent.launcher_creation_utc) { throw 'Original launcher preflight identity unavailable' }
 Record-ObserverPhase 'original-launcher-handle-verified'
 $ownParent=Get-CimInstance Win32_Process -Filter ('ProcessId='+$PID)
 if ($ownParent.ParentProcessId -ne $launcher.Id -or $launcher.HasExited) { throw 'Original observer parent relationship unestablished' }
 Record-ObserverPhase 'observer-parent-verified'
 if ($intent.case -notin @('completion','interruption','preview','settings-only','supervised-portable')) { throw 'Unexpected private test case' }
 $ordinary=$intent.case -ceq 'supervised-portable'
 if ($ordinary) {
  $profileHash='9ff5bf1cf1df5ab6d8c9776edac77c68a9e355d6bf649ede2184d5cf159214be'
  if ($m.ordinary_supervision_contract -cne 'supervised-portable-v1' -or $intent.ordinary_supervision_contract -cne 'supervised-portable-v1' -or
      $m.profile_sha256 -ne $profileHash -or $intent.profile_sha256 -ne $profileHash -or
      (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $evidence 'portable-settings/settings.toml')).Hash -ne $profileHash -or
      $intent.ui_executable_sha256 -ne $m.ui_executable_sha256 -or
      (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $PSScriptRoot 'okur-ui.exe')).Hash -ne $m.ui_executable_sha256) {
   throw 'Independent isolated portable profile or helper identity refused'
  }
 }
 $settingsOnly=$intent.case -ceq 'settings-only'
 if ($settingsOnly -and ($m.settings_only_qualification -cne 'supervised-modal-v1' -or $intent.settings_only_qualification -cne 'supervised-modal-v1')) { throw 'Settings-only observer contract refused' }
 $preview=$intent.case -in @('preview','settings-only')
 $uiExe=Join-Path $PSScriptRoot 'okur-ui.exe'
 if ($preview -and (!$intent.ui_executable_sha256 -or $intent.ui_executable_sha256 -ne $m.ui_executable_sha256 -or (Get-FileHash -Algorithm SHA256 -LiteralPath $uiExe).Hash -ne $intent.ui_executable_sha256)) { throw 'Observer UI helper digest mismatch' }
 $result.phase='launcher-preflight'
 Publish-PrivateReceipt ([ordered]@{launcher_pid=$launcher.Id;launcher_creation_utc=$intent.launcher_creation_utc;launcher_session=$self.SessionId;source=$ExpectedSource;image_path=$exe;exe_sha256=$ExpectedExeSha256;observer_sha256=$ExpectedObserverSha256;observer_pid=$PID;observer_creation_utc=$self.StartTime.ToUniversalTime().ToString('o');retained_launcher_handle=$true}) 'observer-preflight.json'
 Record-ObserverPhase 'preflight-published'
 $preflightClock=[Diagnostics.Stopwatch]::StartNew()
 $receiptPath=Join-Path $evidence 'launch-receipt.json'
 while (!(Test-Path -LiteralPath $receiptPath)) {
  if ($launcher.HasExited -or $preflightClock.ElapsedMilliseconds -ge 15000) { throw 'Original child launch absent after observer preflight' }
  Start-Sleep -Milliseconds 50
 }
 $receipt=Get-Item -LiteralPath $receiptPath
 if (($receipt.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $receipt.Length -gt 16384) { throw 'Invalid launch receipt' }
 $launch=Get-Content -Raw -LiteralPath $receiptPath | ConvertFrom-Json
 if ($launch.pid -le 0 -or $launch.pid -eq $launcher.Id -or $launch.pid -eq $PID -or $launch.launcher_pid -ne $intent.launcher_pid -or $launch.launcher_creation_utc -cne $intent.launcher_creation_utc -or $launch.launcher_session -ne $intent.launcher_session -or $launch.exe_sha256 -ne $ExpectedExeSha256 -or $launch.image_path -cne $exe) { throw 'Unexpected original launch identity' }
 $result.phase='child-readiness'
 Record-ObserverPhase 'child-receipt-read'
 $child=Get-Process -Id ([int]$launch.pid) -ErrorAction Stop
 $childHandle=$child.Handle
 if ($childHandle -eq [IntPtr]::Zero -or $launcher.HasExited -or $child.HasExited) { throw 'Live original handles unavailable' }
 if ($child.SessionId -ne $self.SessionId -or $child.StartTime.ToUniversalTime().ToString('o') -cne $launch.creation_utc -or $child.MainModule.FileName -ine $exe) { throw 'Live original creation/session/image mismatch' }
 $childParent=Get-CimInstance Win32_Process -Filter ('ProcessId='+$child.Id)
 if ($childParent.ParentProcessId -ne $launcher.Id -or $launcher.HasExited -or $child.HasExited) { throw 'Original launcher relationship unestablished' }
 $elapsed=([DateTime]::UtcNow-$child.StartTime.ToUniversalTime()).TotalMilliseconds
 if ($elapsed -lt 0 -or $elapsed -ge 15000) { throw 'Observer arrived outside the original startup window' }
 $clock=[Diagnostics.Stopwatch]::StartNew()
 $result.pid=$child.Id
 $result.creation_utc=$launch.creation_utc
 $result.image_path=$exe
 $result.exe_sha256=$ExpectedExeSha256
 Publish-PrivateReceipt ([ordered]@{pid=$child.Id;creation_utc=$launch.creation_utc;launcher_pid=$launcher.Id;launcher_creation_utc=$launch.launcher_creation_utc;launcher_session=$self.SessionId;image_path=$exe;exe_sha256=$ExpectedExeSha256;observer_pid=$PID;observer_creation_utc=$self.StartTime.ToUniversalTime().ToString('o');retained_original_handle=$true}) 'observer-ready.json'
 Record-ObserverPhase 'original-child-handle-ready'
 $slotStart=[DateTimeOffset]::Parse($intent.slot_start_utc,[Globalization.CultureInfo]::InvariantCulture)
 $slotElapsed=([DateTimeOffset]::UtcNow-$slotStart).TotalMilliseconds
 if ($slotElapsed -lt 0) { throw 'Original supervisor slot clock invalid' }
 $remaining=[Math]::Max(0,[int][Math]::Min(90000-$elapsed-$clock.ElapsedMilliseconds,90000-$slotElapsed))
 # For a preview, independently retain the original UI helper before
 # it can receive its first dialog request. Check only the exact receipt
 # from the original reader and its verified executable/parent.
 $uiReceiptPath=Join-Path $evidence 'ui-launch.json'
 $wait=[Diagnostics.Stopwatch]::StartNew()
 $modalPublished=$false
 while (!$child.WaitForExit(50)) {
  if ($preview -and $null -eq $ui -and (Test-Path -LiteralPath $uiReceiptPath)) {
   $file=Get-Item -LiteralPath $uiReceiptPath
   if (($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $file.Length -gt 4096) { throw 'Invalid original UI launch receipt' }
   $uiLaunch=Get-Content -Raw -LiteralPath $uiReceiptPath | ConvertFrom-Json
   if ($uiLaunch.reader_pid -ne $child.Id -or $uiLaunch.pid -le 0 -or $uiLaunch.pid -in @($PID,$child.Id,$launcher.Id)) { throw 'Invalid original UI child identity' }
   $candidate=Get-Process -Id ([int]$uiLaunch.pid) -ErrorAction Stop
   try {
    $uiHandle=$candidate.Handle
    if ($uiHandle -eq [IntPtr]::Zero -or $candidate.HasExited -or $child.HasExited -or $candidate.SessionId -ne $self.SessionId -or $candidate.MainModule.FileName -ine $uiExe -or $candidate.StartTime.ToFileTimeUtc().ToString() -cne $uiLaunch.creation_filetime) { throw 'Original UI creation/session/image mismatch' }
    $parent=Get-CimInstance Win32_Process -Filter ('ProcessId='+$candidate.Id)
    if ($parent.ParentProcessId -ne $child.Id -or $candidate.HasExited -or $child.HasExited) { throw 'Original UI parent relationship unavailable' }
    # No termination authority until all original identity checks pass.
    $ui=$candidate
    $candidate=$null
    $result.ui_pid=$ui.Id
    $result.ui_creation_filetime=$uiLaunch.creation_filetime
    $result.ui_executable_sha256=$intent.ui_executable_sha256
    $result.ui_forced=$false
    Publish-PrivateReceipt ([ordered]@{pid=$ui.Id;reader_pid=$child.Id;creation_filetime=$uiLaunch.creation_filetime;retained_original_handle=$true}) 'ui-ready.json'
   } finally { if ($null -ne $candidate) { $candidate.Dispose() } }
  }
  # Only the exact original redirected log, after independent original
  # UI retention, can grant a single additional human-interaction period.
  # Preserve the original startup deadline and never renew the allowance.
  if ($settingsOnly -and !$modalPublished -and $null -ne $ui -and !$ui.HasExited -and !$child.HasExited -and !$launcher.HasExited -and $wait.ElapsedMilliseconds -lt $remaining) {
   $logPath=Join-Path $evidence 'stderr.txt'
   $logFile=Get-Item -LiteralPath $logPath
   if ($logFile.PSIsContainer -or ($logFile.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $logFile.Length -gt 2097152) { throw 'Settings-only original log identity refused' }
   $stream=[IO.File]::Open($logPath,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::ReadWrite)
   try {
    if ($stream.Length -gt 2097152) { throw 'Settings-only original log too large' }
    $size=[int]$stream.Length
    $text=''
    if ($size -gt 0) {
     $bytes=New-Object byte[] $size
     $count=$stream.Read($bytes,0,$size)
     $text=[Text.Encoding]::ASCII.GetString($bytes,0,$count)
    }
   } finally { $stream.Dispose() }
   $markers=[regex]::Matches($text,'(?m)^private settings-only actual Settings Center DialogShown\r?\n')
   if ($markers.Count -gt 1) { throw 'Duplicate Settings Center opening receipt' }
   if ($markers.Count -eq 1) {
    $seen=[int][Math]::Ceiling($slotElapsed+$wait.ElapsedMilliseconds)
    if ($seen -lt 0 -or $seen -ge 90000 -or $wait.ElapsedMilliseconds -ge $remaining -or $ui.HasExited -or $child.HasExited -or $launcher.HasExited) { throw 'Settings-only modal arrived outside original startup slot' }
    $deadline=$seen+300000
    Publish-PrivateReceipt ([ordered]@{reader_pid=$child.Id;reader_creation_utc=$launch.creation_utc;observer_pid=$PID;ui_pid=$ui.Id;ui_creation_filetime=$uiLaunch.creation_filetime;slot_start_utc=$intent.slot_start_utc;slot_elapsed_ms=$seen;deadline_slot_ms=$deadline}) 'settings-modal-ready.json'
    $result.modal_slot_elapsed_ms=$seen
    $result.modal_deadline_slot_ms=$deadline
    $remaining=[Math]::Min($remaining+300000,$wait.ElapsedMilliseconds+300000)
    $modalPublished=$true
   }
  }
  if ($wait.ElapsedMilliseconds -ge $remaining) {
   $result.status='deadline-unestablished-drain'
   $result.forced=$true
   $child.Kill()
   if (!$child.WaitForExit(2000)) { throw 'Independent original-child termination unestablished' }
   throw 'Independent observer deadline; no native drain proof'
  }
 }
 if ($settingsOnly) {
  if (!$modalPublished) { throw 'Original settings-only DialogShown never independently observed' }
  $result.modal_exit_slot_ms=[int][Math]::Ceiling($slotElapsed+$wait.ElapsedMilliseconds)
  if ($result.modal_exit_slot_ms -lt $result.modal_slot_elapsed_ms -or $result.modal_exit_slot_ms -gt $result.modal_deadline_slot_ms) { throw 'Original settings-only exit outside bounded modal slot' }
 }
 if ($preview) {
  if ($null -eq $ui) { throw 'Original UI helper was never independently retained' }
  if (!$ui.WaitForExit(0) -or $ui.ExitCode -ne 0) { throw 'Original UI helper clean exit unestablished' }
  $result.ui_exit_code=$ui.ExitCode
 }
 $result.status='observed-original-exit'
 $result.exit_code=$child.ExitCode
} catch {
 $result.error=$_.Exception.Message
 throw
} finally {
 if ($null -ne $ui) {
  try {
   if (!$ui.HasExited) {
    $result.ui_forced=$true
    $ui.Kill()
    if (!$ui.WaitForExit(2000)) { $result.ui_finalization='unestablished' }
   }
  } finally { $ui.Dispose() }
 }
 if ($null -ne $child) { $child.Dispose() }
 if ($null -ne $launcher) { $launcher.Dispose() }
 if ($null -ne $self) { $self.Dispose() }
 Publish-PrivateReceipt $result 'observer-finish.json'
}
