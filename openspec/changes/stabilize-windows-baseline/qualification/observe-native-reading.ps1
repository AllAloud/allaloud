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
$exe=Join-Path $PSScriptRoot 'okur.exe'
$runner=Join-Path $PSScriptRoot 'run-prebuilt-native-reading.ps1'
$m=Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'build-manifest.json') | ConvertFrom-Json
if ($m.source -cne $ExpectedSource -or $m.architecture -cne $Architecture -or $m.executable_sha256 -ne $ExpectedExeSha256 -or $m.observer_sha256 -ne $ExpectedObserverSha256 -or (Get-FileHash -Algorithm SHA256 -LiteralPath $exe).Hash -ne $ExpectedExeSha256 -or (Get-FileHash -Algorithm SHA256 -LiteralPath $PSCommandPath).Hash -ne $ExpectedObserverSha256 -or (Get-FileHash -Algorithm SHA256 -LiteralPath $runner).Hash -ne $m.runner_sha256) { throw 'Observer artifact identity mismatch' }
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
 $ownParent=Get-CimInstance Win32_Process -Filter ('ProcessId='+$PID)
 if ($ownParent.ParentProcessId -ne $launcher.Id -or $launcher.HasExited) { throw 'Original observer parent relationship unestablished' }
 $result.phase='launcher-preflight'
 Publish-PrivateReceipt ([ordered]@{launcher_pid=$launcher.Id;launcher_creation_utc=$intent.launcher_creation_utc;launcher_session=$self.SessionId;source=$ExpectedSource;image_path=$exe;exe_sha256=$ExpectedExeSha256;observer_sha256=$ExpectedObserverSha256;observer_pid=$PID;observer_creation_utc=$self.StartTime.ToUniversalTime().ToString('o');retained_launcher_handle=$true}) 'observer-preflight.json'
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
 $slotStart=[DateTimeOffset]::Parse($intent.slot_start_utc,[Globalization.CultureInfo]::InvariantCulture)
 $slotElapsed=([DateTimeOffset]::UtcNow-$slotStart).TotalMilliseconds
 if ($slotElapsed -lt 0) { throw 'Original supervisor slot clock invalid' }
 $remaining=[Math]::Max(0,[int][Math]::Min(90000-$elapsed-$clock.ElapsedMilliseconds,90000-$slotElapsed))
 if (!$child.WaitForExit($remaining)) {
  $result.status='deadline-unestablished-drain'
  $result.forced=$true
  $child.Kill()
  if (!$child.WaitForExit(2000)) { throw 'Independent original-child termination unestablished' }
  throw 'Independent observer deadline; no native drain proof'
 }
 $result.status='observed-original-exit'
 $result.exit_code=$child.ExitCode
} catch {
 $result.error=$_.Exception.Message
 throw
} finally {
 if ($null -ne $child) { $child.Dispose() }
 if ($null -ne $launcher) { $launcher.Dispose() }
 if ($null -ne $self) { $self.Dispose() }
 Publish-PrivateReceipt $result 'observer-finish.json'
}
