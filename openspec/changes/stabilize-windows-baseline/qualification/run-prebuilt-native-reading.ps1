# D0-coordinated private test only. No build/install/settings changes.
[CmdletBinding()]
param(
 [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{40}$')][string]$ExpectedSource,
 [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedExeSha256,
 [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedRunnerSha256,
 [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedObserverSha256,
 [Parameter(Mandatory)][ValidateSet('x64','arm64')][string]$Architecture,
 [Parameter(Mandatory)][ValidateSet('completion','interruption','preview','settings-only','supervised-portable')][string]$Case,
 [Parameter(Mandatory)][ValidateSet('edge','none')][string]$Browser,
 [Parameter(Mandatory)][string]$EvidenceDirectory,
 [ValidatePattern('^HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Speech\\Voices\\TokenEnums\\NaturalVoiceEnumerator\\MicrosoftWindows\.Voice\.[A-Za-z0-9.-]+$')][string]$NaturalVoiceId,
 [ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedUiSha256,
 [ValidateRange(-10,10)][int]$ProfileRate=0,
 [ValidateRange(0,100)][int]$ProfileVolume=100,
 [string]$PreviousPreviewEvidence,
 [ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedSavedProfileSha256,
 [switch]$AuthorizeGuestForegroundCheck,
 [ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedForegroundTestSha256,
 [Parameter(Mandatory)][switch]$AuthorizedTestSlot
)
$ErrorActionPreference='Stop'
# A fresh child-only TEMP may contain native auxiliary SQLite scratch
# even after a successful reader exit. Only the observed flat family is
# eligible; never sweep an unknown directory or unrelated user TEMP.
# Called only after original zero exit, empty private job and both EOFs.
function Retire-PrivateSqliteScratch([string]$Root,[DateTime]$CreatedAfter) {
 $rootItem=Get-Item -LiteralPath $Root -Force
 if (!$rootItem.PSIsContainer -or ($rootItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Private scratch root identity refused' }
 $items=@(Get-ChildItem -LiteralPath $Root -Force)
 if ($items.Count -eq 0) { return 'empty' }
 if ($items.Count -ne 4) { throw 'Unknown private scratch inventory' }
 $db=@($items | Where-Object {$_.Name -cmatch '^[0-9a-f]{32}\.db$'})
 if ($db.Count -ne 1) { throw 'Unknown private scratch database identity' }
 $names=@($db[0].Name,($db[0].Name+'-shm'),($db[0].Name+'-wal'),($db[0].Name+'.ses'))
 $handles=@()
 try {
  foreach ($name in $names) {
   $match=@($items | Where-Object {$_.Name -ceq $name})
   if ($match.Count -ne 1) { throw 'Incomplete private scratch family' }
   $file=$match[0]
   if ($file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $file.CreationTimeUtc -lt $CreatedAfter -or $file.Length -le 0 -or $file.Length -gt 8388608) { throw 'Private scratch file identity or bound refused' }
   $handle=[IO.File]::Open($file.FullName,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::None)
   $handles+=@($handle)
   if ($handle.Length -ne $file.Length) { throw 'Private scratch extent changed' }
   if ($name -ceq $db[0].Name) {
    $bytes=New-Object byte[] 16
    if ($handle.Read($bytes,0,16) -ne 16 -or [BitConverter]::ToString($bytes) -cne '53-51-4C-69-74-65-20-66-6F-72-6D-61-74-20-33-00') { throw 'Private SQLite header refused' }
   } elseif ($name.EndsWith('-wal')) {
    $bytes=New-Object byte[] 4
    if ($handle.Read($bytes,0,4) -ne 4 -or [BitConverter]::ToString($bytes) -cnotin @('37-7F-06-82','37-7F-06-83')) { throw 'Private WAL header refused' }
   } elseif ($name.EndsWith('-shm')) {
    if ($handle.Length -lt 32768 -or $handle.Length % 32768 -ne 0) { throw 'Private SHM extent refused' }
   } elseif ($handle.Length -gt 4096) { throw 'Private session sidecar extent refused' }
  }
 } finally { foreach ($handle in $handles) { $handle.Dispose() } }
 # Validate the whole family before deleting any exact path. Nonrecursive,
 # no wildcard, and final empty inventory is independently required.
 foreach ($name in $names) {
  $path=Join-Path $Root $name
  $file=Get-Item -LiteralPath $path -Force
  if ($file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $file.CreationTimeUtc -lt $CreatedAfter) { throw 'Private scratch identity changed before retirement' }
  [IO.File]::Delete($path)
 }
 if (@(Get-ChildItem -LiteralPath $Root -Force).Count -ne 0) { throw 'Private scratch retirement incomplete' }
 return 'sqlite-family-retired'
}
if (!$AuthorizedTestSlot) { throw 'D0-coordinated authorized test slot required' }
if (![Environment]::UserInteractive -or [Diagnostics.Process]::GetCurrentProcess().SessionId -eq 0) { throw 'Interactive session required' }
# PSReadLine 2.0.0 in an interactive PS5.1 console defines a conflicting
# RuntimeInformation type with no architecture properties. Bind the actual
# .NET Framework assembly, never the unqualified PowerShell type cache.
if ($PSVersionTable.PSVersion.Major -ne 5 -or $PSVersionTable.PSVersion.Minor -ne 1) { throw 'Exact native Windows PowerShell 5.1 required' }
if ([System.Runtime.InteropServices.RuntimeInformation, mscorlib]::OSArchitecture.ToString().ToLowerInvariant() -ne $Architecture -or [System.Runtime.InteropServices.RuntimeInformation, mscorlib]::ProcessArchitecture.ToString().ToLowerInvariant() -ne $Architecture) { throw 'Native Windows and PowerShell architecture required' }
$ordinary=$Case -ceq 'supervised-portable'
if (($ordinary -and $Browser -cne 'none') -or (!$ordinary -and $Browser -cne 'edge')) { throw 'Exact private case/browser contract required' }
$m=Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'build-manifest.json') | ConvertFrom-Json
$target=if ($Architecture -eq 'arm64') {'aarch64-pc-windows-msvc'} else {'x86_64-pc-windows-msvc'}
$exe=Join-Path $PSScriptRoot 'okur.exe'
$observerScript=Join-Path $PSScriptRoot 'observe-native-reading.ps1'
$observerHash=(Get-FileHash -Algorithm SHA256 -LiteralPath $observerScript).Hash
$exeHash=(Get-FileHash -Algorithm SHA256 -LiteralPath $exe).Hash
$runnerHash=(Get-FileHash -Algorithm SHA256 -LiteralPath $PSCommandPath).Hash
if ($m.source -cne $ExpectedSource -or $m.target -cne $target -or $m.architecture -cne $Architecture -or $m.build -cne 'passed' -or $m.source_gates -cne 'passed' -or $m.native_execution -cne 'not-run' -or $m.browser -cne $Browser -or (!$ordinary -and $m.browser_native_tests -cne 'passed') -or $exeHash -ne $ExpectedExeSha256 -or $exeHash -ne $m.executable_sha256 -or $runnerHash -ne $ExpectedRunnerSha256 -or $runnerHash -ne $m.runner_sha256 -or $observerHash -ne $ExpectedObserverSha256 -or $observerHash -ne $m.observer_sha256) { throw 'Artifact identity mismatch' }
$uiExe=Join-Path $PSScriptRoot 'okur-ui.exe'
if ($ordinary) {
 # The reviewed portable lane uses only the sealed fixture profile.
 # A fixture or package manifest is provenance, not human authorization.
 $profileTemplate=Join-Path $PSScriptRoot 'supervised-portable-profile.toml'
 $profileHash='9ff5bf1cf1df5ab6d8c9776edac77c68a9e355d6bf649ede2184d5cf159214be'
 if ($m.ordinary_supervision_contract -cne 'supervised-portable-v1' -or
     $m.profile_sha256 -ne $profileHash -or
     (Get-FileHash -Algorithm SHA256 -LiteralPath $profileTemplate).Hash -ne $profileHash -or
     !$ExpectedUiSha256 -or $m.ui_executable_sha256 -ne $ExpectedUiSha256 -or
     (Get-FileHash -Algorithm SHA256 -LiteralPath $uiExe).Hash -ne $ExpectedUiSha256 -or
     $NaturalVoiceId -or $PreviousPreviewEvidence -or $ExpectedSavedProfileSha256 -or
     $PSBoundParameters.ContainsKey('ProfileRate') -or $PSBoundParameters.ContainsKey('ProfileVolume') -or
     $AuthorizeGuestForegroundCheck -or $ExpectedForegroundTestSha256 -or $m.foreground_qualification) {
   throw 'Exact isolated portable profile/manifest required'
 }
 $NaturalVoiceId='HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Speech\Voices\TokenEnums\NaturalVoiceEnumerator\MicrosoftWindows.Voice.en-US.Aria.2'
 $ProfileRate=2
 $ProfileVolume=100
}
$settingsOnly=$Case -ceq 'settings-only'
$modalCase=$Case -in @('preview','settings-only')
if ($settingsOnly -and $m.settings_only_qualification -cne 'supervised-modal-v1') { throw 'Settings-only qualification contract required' }
if ($modalCase) {
 if (!$NaturalVoiceId -or !$ExpectedUiSha256 -or !$m.ui_executable_sha256 -or (Get-FileHash -Algorithm SHA256 -LiteralPath $uiExe).Hash -ne $ExpectedUiSha256 -or $m.ui_executable_sha256 -ne $ExpectedUiSha256) { throw 'Private preview requires exact selected natural voice and sealed UI helper' }
}
# A separate build-only ARM64 staging artifact may lack only the hosted
# foreground witness. It must perform the same actual helper test here,
# before creating any reader or observer. No receipt supplied by a caller
# can substitute for this fresh test.
$guestForeground=$m.foreground_qualification -ceq 'guest-required-v1'
if ($m.foreground_qualification -and !$guestForeground) { throw 'Unknown foreground qualification contract' }
if ($guestForeground) {
 if ($Architecture -cne 'arm64' -or !$AuthorizeGuestForegroundCheck -or !$ExpectedForegroundTestSha256 -or !$ExpectedUiSha256) { throw 'Explicit exact guest foreground qualification required' }
 $foregroundScript=Join-Path $PSScriptRoot 'test-native-ui-dialog.ps1'
 $hostedReceipt=Join-Path $PSScriptRoot 'native-ui-dialog.json'
 if ($m.foreground_test_sha256 -ne $ExpectedForegroundTestSha256 -or (Get-FileHash -Algorithm SHA256 -LiteralPath $foregroundScript).Hash -ne $ExpectedForegroundTestSha256 -or $m.ui_executable_sha256 -ne $ExpectedUiSha256 -or (Get-FileHash -Algorithm SHA256 -LiteralPath $uiExe).Hash -ne $ExpectedUiSha256 -or (Get-FileHash -Algorithm SHA256 -LiteralPath $hostedReceipt).Hash -ne $m.native_ui_dialog_receipt_sha256) { throw 'Exact guest foreground test identity mismatch' }
 $wrapperReceipt=Join-Path $PSScriptRoot 'ps51-receipt.json'
 if ($m.foreground_gate_controls -cne 'v1' -or $m.profile_restart_parameters -cne 'exact-private-restart-v1' -or $m.wrapper_qualification -cne 'native PS5.1 supervised benign child and native idle UI helper; actual reader gate refusal only' -or (Get-FileHash -Algorithm SHA256 -LiteralPath $wrapperReceipt).Hash -ne $m.wrapper_receipt_sha256) { throw 'Original hosted supervisor qualification required for pending build' }
 $wrapper=Get-Content -Raw -LiteralPath $wrapperReceipt | ConvertFrom-Json
 if ($wrapper.source -cne $ExpectedSource -or $wrapper.architecture -cne 'arm64' -or $wrapper.sealed_exe_sha256 -ne $ExpectedExeSha256 -or $wrapper.runner_sha256 -ne $ExpectedRunnerSha256 -or $wrapper.observer_sha256 -ne $ExpectedObserverSha256 -or $wrapper.actual_executable_gate_refusal -cne 'passed' -or $wrapper.cases.Count -ne 33 -or $m.private_scratch_retirement -cne 'v1' -or @($wrapper.cases | Where-Object {$_.case -ceq 'sqlite-scratch' -and $_.expected -ceq 'passed-process-pending-independent-review'}).Count -ne 1 -or @($wrapper.cases | Where-Object {$_.case -ceq 'invalid-sqlite-scratch' -and $_.expected -ceq 'fixture-cleanup-unestablished'}).Count -ne 1 -or $m.private_job_containment -cne 'v1' -or @($wrapper.cases | Where-Object {$_.case -ceq 'crash-residual' -and $_.expected -ceq 'fixture-process-drain-unestablished'}).Count -ne 1 -or @($wrapper.cases | Where-Object {$_.result -cne 'PASS'}).Count -ne 0) { throw 'Original hosted supervisor receipt incomplete' }
 $hosted=Get-Content -Raw -LiteralPath $hostedReceipt | ConvertFrom-Json
 if ($hosted.source -cne $ExpectedSource -or $hosted.architecture -cne 'arm64' -or $hosted.ui_executable_sha256 -ne $ExpectedUiSha256 -or $hosted.test_sha256 -ne $ExpectedForegroundTestSha256 -or $hosted.shown -ne $false -or $hosted.forced -ne $false -or $hosted.original_window_present_at_failure -ne $true -or $null -eq $hosted.observed_exit_code -or $hosted.observed_exit_code -ne 0 -or $hosted.helper_diagnostic.Trim() -cne 'okur-ui: original dialog foreground confirmation expired') { throw 'Hosted failure is not the isolated clean foreground refusal' }
} elseif ($AuthorizeGuestForegroundCheck -or $ExpectedForegroundTestSha256) { throw 'Guest foreground check is only for a separately sealed pending artifact' }
$stream=[IO.File]::OpenRead($exe)
$reader=[IO.BinaryReader]::new($stream)
try {
 if ($reader.ReadUInt16() -ne 0x5a4d) { throw 'MZ header absent' }
 $stream.Position=0x3c
 $offset=$reader.ReadUInt32()
 if ($offset -gt $stream.Length-6) { throw 'Invalid PE offset' }
 $stream.Position=$offset
 if ($reader.ReadUInt32() -ne 0x4550) { throw 'PE header absent' }
 $machine=$reader.ReadUInt16()
 $expected=if ($Architecture -eq 'arm64') {0xaa64} else {0x8664}
 if ($machine -ne $expected -or $machine -ne $m.pe_machine) { throw 'PE architecture mismatch' }
} finally { $reader.Dispose() }
if (!$NaturalVoiceId -and ($PSBoundParameters.ContainsKey('ProfileRate') -or $PSBoundParameters.ContainsKey('ProfileVolume'))) { throw 'Explicit voice required for rate/volume' }
$restartBytes=$null
if ($PreviousPreviewEvidence -or $ExpectedSavedProfileSha256) {
 if (!$modalCase -or !$PreviousPreviewEvidence -or !$ExpectedSavedProfileSha256 -or !$NaturalVoiceId) { throw 'Restart requires a prior private preview, exact saved digest and selected voice' }
 $prior=[IO.Path]::GetFullPath($PreviousPreviewEvidence)
 $priorRoot=Get-Item -LiteralPath $prior
 $priorSettings=Get-Item -LiteralPath (Join-Path $prior 'preview-settings')
 $priorManifest=Get-Item -LiteralPath (Join-Path $prior 'run-manifest.json')
 $priorMarker=Get-Item -LiteralPath (Join-Path $priorSettings.FullName 'allaloud-private-selected-settings.marker')
 $priorFile=Get-Item -LiteralPath (Join-Path $priorSettings.FullName 'settings.toml')
 if (!$priorRoot.PSIsContainer -or !$priorSettings.PSIsContainer -or $priorManifest.PSIsContainer -or $priorMarker.PSIsContainer -or $priorFile.PSIsContainer -or @($priorRoot,$priorSettings,$priorManifest,$priorMarker,$priorFile | Where-Object { $_.Attributes -band [IO.FileAttributes]::ReparsePoint }).Count -ne 0 -or $priorManifest.Length -gt 16384 -or $priorMarker.Length -gt 128 -or $priorFile.Length -gt 65536) { throw 'Original marked private restart evidence unavailable' }
 if ([IO.File]::ReadAllText($priorMarker.FullName) -cne ("allaloud-private-selected-settings-v1"+[char]10)) { throw 'Original private marker mismatch' }
 $previous=Get-Content -Raw -LiteralPath $priorManifest.FullName | ConvertFrom-Json
 if ($previous.source -cne $ExpectedSource -or $previous.executable_sha256 -ne $ExpectedExeSha256 -or $previous.case -cne $Case -or $previous.native_protocol -cne 'passed-process-pending-independent-review' -or $previous.ui_cleanup -cne 'original-clean-exit-observed' -or $previous.independent_observer -cne 'original-exit-observed' -or $previous.log_drain -cne 'passed' -or $null -eq $previous.exit_code -or $previous.exit_code -ne 0) { throw 'Original private preview not completed' }
 # Hash the exact bytes retained for the new private file, not a second
 # read of a file that might have changed. The Rust private loader checks
 # the requested profile before any native initialization.
 $restartBytes=[IO.File]::ReadAllBytes($priorFile.FullName)
 if ($restartBytes.Length -eq 0 -or $restartBytes.Length -gt 65536) { throw 'Original saved private profile size invalid' }
 $sha=[Security.Cryptography.SHA256]::Create()
 try { $actual=([BitConverter]::ToString($sha.ComputeHash($restartBytes))).Replace('-','') } finally { $sha.Dispose() }
 if ($actual -ne $ExpectedSavedProfileSha256) { throw 'Original saved private profile digest mismatch' }
}
$evidence=[IO.Path]::GetFullPath($EvidenceDirectory).TrimEnd([char]92)
if (Test-Path -LiteralPath $evidence) { throw 'New private evidence directory required' }
[void](New-Item -ItemType Directory -Path $evidence)
$guestForegroundHash=$null
if ($guestForeground) {
 $guestReceipt=Join-Path $evidence 'guest-foreground.json'
 & $foregroundScript -Executable $uiExe -ReceiptPath $guestReceipt -ExpectedSource $ExpectedSource -ExpectedUiSha256 $ExpectedUiSha256 -ExpectedTestSha256 $ExpectedForegroundTestSha256 -Architecture $Architecture -AuthorizedDiagnostic
 $fresh=Get-Content -Raw -LiteralPath $guestReceipt | ConvertFrom-Json
 if ($fresh.source -cne $ExpectedSource -or $fresh.architecture -cne $Architecture -or $fresh.ui_executable_sha256 -ne $ExpectedUiSha256 -or $fresh.test_sha256 -ne $ExpectedForegroundTestSha256 -or $fresh.session -ne [Diagnostics.Process]::GetCurrentProcess().SessionId -or !$fresh.creation_utc -or $fresh.pid -le 0 -or $fresh.shown -ne $true -or $fresh.clean_exit -ne $true -or $fresh.stdout_eof -ne $true -or $fresh.stderr_eof -ne $true -or $fresh.forced -ne $false -or $null -eq $fresh.exit_code -or $fresh.exit_code -ne 0) { throw 'Fresh guest foreground qualification incomplete; reader not launched' }
 $guestForegroundHash=(Get-FileHash -Algorithm SHA256 -LiteralPath $guestReceipt).Hash
 Write-Host 'Actual exact guest helper foreground and clean exit verified; original reader supervision may begin.'
}
$fixtureRoot=Join-Path $evidence 'fixture-temp'
[void](New-Item -ItemType Directory -Path $fixtureRoot)
$fixtureCreated=(Get-Item -LiteralPath $fixtureRoot).CreationTimeUtc
if ($modalCase) {
 $settings=Join-Path $evidence 'preview-settings'
 [void](New-Item -ItemType Directory -Path $settings)
 [IO.File]::WriteAllText((Join-Path $settings 'allaloud-private-selected-settings.marker'),"allaloud-private-selected-settings-v1"+[char]10,[Text.UTF8Encoding]::new($false))
 if ($null -ne $restartBytes) {
  [IO.File]::WriteAllBytes((Join-Path $settings 'settings.toml'),$restartBytes)
 } else {
  $voiceJson=ConvertTo-Json -InputObject $NaturalVoiceId -Compress
  $toml='speech_mode = "full"'+[char]10+'[voice]'+[char]10+'synthesizer = "sapi5"'+[char]10+'voice = '+$voiceJson+[char]10+'rate = '+$ProfileRate.ToString([Globalization.CultureInfo]::InvariantCulture)+[char]10+'volume = '+$ProfileVolume.ToString([Globalization.CultureInfo]::InvariantCulture)+[char]10
  [IO.File]::WriteAllText((Join-Path $settings 'settings.toml'),$toml,[Text.UTF8Encoding]::new($false))
 }
 # Preserve just the original private settings bytes for independent
 # before/after/restart comparison. Never copy an ordinary user profile.
 [IO.File]::Copy((Join-Path $settings 'settings.toml'),(Join-Path $evidence 'initial-private-settings.toml'),$false)
}
if ($ordinary) {
 $settings=Join-Path $evidence 'portable-settings'
 [void](New-Item -ItemType Directory -Path $settings)
 [IO.File]::Copy($profileTemplate,(Join-Path $settings 'settings.toml'),$false)
 if ((Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $settings 'settings.toml')).Hash -ne $profileHash -or
     @(Get-ChildItem -LiteralPath $settings -Force).Count -ne 1) { throw 'Isolated profile copy mismatch' }
}
$observerTemp=Join-Path $evidence 'observer-temp'
[void](New-Item -ItemType Directory -Path $observerTemp)
$result=[ordered]@{source=$ExpectedSource;target=$target;case=$Case;browser=$Browser;executable_sha256=$exeHash;runner_sha256=$runnerHash;observer_sha256=$observerHash;guest_foreground_sha256=$guestForegroundHash;guest_foreground_test_sha256=$ExpectedForegroundTestSha256;selected_natural_voice=$NaturalVoiceId;selected_rate=$ProfileRate;selected_volume=$ProfileVolume;restart_saved_profile_sha256=$ExpectedSavedProfileSha256;ui_executable_sha256=$ExpectedUiSha256;start_utc=[DateTime]::UtcNow.ToString('o');native_protocol='failed-or-blocked';acoustic='requires-independent-witness';physical_input='not-tested';coexistence='not-tested';rollback='not-tested'}
$process=$null
$observer=$null
$observerStarted=$false
$started=$false
$stdoutFile=$null
$stderrFile=$null
$stdoutCopy=$null
$stderrCopy=$null
$job=$null
try {

# Private unnamed job: only the original gated reader and its descendants
# enter this job. It is never attached to an existing browser or user process.
# The handle is non-inheritable; supervisor loss closes the last handle.
if (!('AllAloudPrivateFixtureJobV1' -as [type])) {
 Add-Type -TypeDefinition @"
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
public static class AllAloudPrivateFixtureJobV1 {
 [StructLayout(LayoutKind.Sequential)]
 private struct BasicLimits {
  public long PerProcessTime, PerJobTime;
  public uint Flags;
  public UIntPtr MinimumWorkingSet, MaximumWorkingSet;
  public uint ActiveProcessLimit;
  public UIntPtr Affinity;
  public uint PriorityClass, SchedulingClass;
 }
 [StructLayout(LayoutKind.Sequential)]
 private struct IoCounters {
  public ulong ReadOperations, WriteOperations, OtherOperations;
  public ulong ReadBytes, WriteBytes, OtherBytes;
 }
 [StructLayout(LayoutKind.Sequential)]
 private struct ExtendedLimits {
  public BasicLimits Basic;
  public IoCounters Io;
  public UIntPtr ProcessMemoryLimit, JobMemoryLimit, PeakProcessMemory, PeakJobMemory;
 }
 [StructLayout(LayoutKind.Sequential)]
 private struct Accounting {
  public long TotalUser, TotalKernel, PeriodUser, PeriodKernel;
  public uint TotalPageFaults, TotalProcesses, ActiveProcesses, TerminatedProcesses;
 }
 [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
 private static extern SafeFileHandle CreateJobObject(IntPtr attributes, string name);
 [DllImport("kernel32.dll", SetLastError=true)]
 private static extern bool SetInformationJobObject(SafeFileHandle job, int kind, ref ExtendedLimits info, uint length);
 [DllImport("kernel32.dll", SetLastError=true)]
 private static extern bool AssignProcessToJobObject(SafeFileHandle job, IntPtr process);
 [DllImport("kernel32.dll", SetLastError=true)]
 private static extern bool IsProcessInJob(IntPtr process, SafeFileHandle job, out bool member);
 [DllImport("kernel32.dll", SetLastError=true)]
 private static extern bool QueryInformationJobObject(SafeFileHandle job, int kind, out Accounting info, uint length, IntPtr returnedLength);
 [DllImport("kernel32.dll", SetLastError=true)]
 private static extern bool TerminateJobObject(SafeFileHandle job, uint exitCode);
 private static Win32Exception Error() { return new Win32Exception(Marshal.GetLastWin32Error()); }
 public static SafeFileHandle Create() {
  SafeFileHandle job = CreateJobObject(IntPtr.Zero, null);
  if (job.IsInvalid) { var error = Error(); job.Dispose(); throw error; }
  try {
   ExtendedLimits limits = new ExtendedLimits();
   limits.Basic.Flags = 0x2000; // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
   if (!SetInformationJobObject(job, 9, ref limits, (uint)Marshal.SizeOf(typeof(ExtendedLimits)))) throw Error();
   return job;
  } catch { job.Dispose(); throw; }
 }
 public static void Attach(SafeFileHandle job, IntPtr process) {
  if (!AssignProcessToJobObject(job, process)) throw Error();
  bool member;
  if (!IsProcessInJob(process, job, out member)) throw Error();
  if (!member) throw new InvalidOperationException("Original private process not in job");
 }
 public static uint Active(SafeFileHandle job) {
  Accounting accounting;
  if (!QueryInformationJobObject(job, 1, out accounting, (uint)Marshal.SizeOf(typeof(Accounting)), IntPtr.Zero)) throw Error();
  return accounting.ActiveProcesses;
 }
 public static void Retire(SafeFileHandle job) {
  if (!TerminateJobObject(job, 1)) throw Error();
 }
}
"@
}

 $job=[AllAloudPrivateFixtureJobV1]::Create()
 $result.private_job_contract='v1'
 if ($ordinary) {
  $arguments=@('beta-start','--supervised-test','--settings',('"'+$settings+'"'))
  $result.ordinary_supervision_contract='supervised-portable-v1'
  $result.profile_sha256=$profileHash
 } elseif ($settingsOnly) {
  $arguments=@('qualify-native-settings','--render-endpoint','--await-supervisor','--private-settings',('"'+$settings+'"'),'--profile-voice',$NaturalVoiceId,'--profile-rate',$ProfileRate.ToString([Globalization.CultureInfo]::InvariantCulture),'--profile-volume',$ProfileVolume.ToString([Globalization.CultureInfo]::InvariantCulture))
  $result.settings_only_qualification='supervised-modal-v1'
 } else {
 $arguments=@('qualify-native-reading','--render-endpoint','--edge','--await-supervisor')
 if ($NaturalVoiceId) {
  $arguments+=@('--selected-profile','--profile-voice',$NaturalVoiceId)
  if ($PSBoundParameters.ContainsKey('ProfileRate')) { $arguments+=@('--profile-rate',$ProfileRate.ToString([Globalization.CultureInfo]::InvariantCulture)) }
  if ($PSBoundParameters.ContainsKey('ProfileVolume')) { $arguments+=@('--profile-volume',$ProfileVolume.ToString([Globalization.CultureInfo]::InvariantCulture)) }
 }
 if ($Case -eq 'interruption') {$arguments+='--interrupt-after-start'}
 if ($Case -ceq 'preview') { $arguments+=@('--private-preview-settings',('"'+$settings+'"')) }
 }
 Write-Host 'Private synthetic test. Ctrl+C in this console requests cooperative stop after host attachment. Speech is held until the independent observer retains the live original process.'
 # Own the native process handle from creation. Windows PowerShell
 # 5.1 Start-Process -PassThru can return a null ExitCode even after
 # WaitForExit; opening a handle later races a fast child exit.
 $stdoutFile=[IO.File]::Open((Join-Path $evidence 'stdout.txt'),[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::Read)
 # Settings-only readiness is observed while the pipe is live. Do not
 # hide a short original DialogShown line in a buffered destination.
 if ($settingsOnly) {
  $stderrFile=[IO.FileStream]::new((Join-Path $evidence 'stderr.txt'),[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::Read,1,$true)
 } else {
  $stderrFile=[IO.File]::Open((Join-Path $evidence 'stderr.txt'),[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::Read)
 }
 $info=[Diagnostics.ProcessStartInfo]::new()
 $info.FileName=$exe
 # Arguments are the fixed synthetic flags above, not user-supplied text.
 $info.Arguments=$arguments -join ' '
 $info.WorkingDirectory=$evidence
 $info.UseShellExecute=$false
 $info.CreateNoWindow=$false
 $info.RedirectStandardOutput=$true
 $info.RedirectStandardError=$true
 $info.RedirectStandardInput=$true
 $info.EnvironmentVariables['TEMP']=$fixtureRoot
 $info.EnvironmentVariables['TMP']=$fixtureRoot
 $process=[Diagnostics.Process]::new()
 $process.StartInfo=$info
 # Prewarm the observer while no native child exists. The total slot
 # still uses the original 90-second bound, starting at preflight.
 # Cold native PS5.1 startup may use up to 30s of that SAME slot;
 # the 15s live-child readiness and 2s emergency bounds are unchanged.
 $clock=[Diagnostics.Stopwatch]::StartNew()
 $launcher=[Diagnostics.Process]::GetCurrentProcess()
 try {
  $intent=[ordered]@{launcher_pid=$launcher.Id;launcher_creation_utc=$launcher.StartTime.ToUniversalTime().ToString('o');launcher_session=$launcher.SessionId;source=$ExpectedSource;image_path=$exe;exe_sha256=$exeHash;observer_sha256=$observerHash;case=$Case;guest_foreground_sha256=$guestForegroundHash;guest_foreground_test_sha256=$ExpectedForegroundTestSha256;selected_natural_voice=$NaturalVoiceId;selected_rate=$ProfileRate;selected_volume=$ProfileVolume;restart_saved_profile_sha256=$ExpectedSavedProfileSha256;ui_executable_sha256=$ExpectedUiSha256;slot_start_utc=[DateTimeOffset]::UtcNow.ToString('o')}
  if ($settingsOnly) { $intent.settings_only_qualification='supervised-modal-v1' }
  if ($ordinary) {
   $intent.ordinary_supervision_contract='supervised-portable-v1'
   $intent.profile_sha256=$profileHash
  }
  $intent | ConvertTo-Json | Set-Content -Encoding utf8 -LiteralPath (Join-Path $evidence 'launch-intent.json')
 } finally { $launcher.Dispose() }
 $observerInfo=[Diagnostics.ProcessStartInfo]::new()
 $observerInfo.FileName=Join-Path $PSHOME 'powershell.exe'
 $observerInfo.Arguments='-NoProfile -NonInteractive -File "'+$observerScript+'" -ExpectedSource '+$ExpectedSource+' -ExpectedExeSha256 '+$exeHash+' -ExpectedObserverSha256 '+$observerHash+' -Architecture '+$Architecture+' -EvidenceDirectory "'+$evidence+'"'
 $observerInfo.UseShellExecute=$false
 $observerInfo.CreateNoWindow=$true
 $observerInfo.WorkingDirectory=$evidence
 $observerInfo.EnvironmentVariables['TEMP']=$observerTemp
 $observerInfo.EnvironmentVariables['TMP']=$observerTemp
 $observer=[Diagnostics.Process]::new()
 $observer.StartInfo=$observerInfo
 if (!$observer.Start()) { throw 'Independent observer launch failed' }
 $observerStarted=$true
 $preflightPath=Join-Path $evidence 'observer-preflight.json'
 while (!(Test-Path -LiteralPath $preflightPath)) {
  if ($clock.ElapsedMilliseconds -ge 30000 -or $observer.HasExited) {
   $result.native_protocol='observer-preflight-unestablished'
   $result.observer_preflight_failure_elapsed_ms=$clock.ElapsedMilliseconds
   if ($observer.HasExited) { $result.observer_preflight_exit_code=$observer.ExitCode }
   throw 'Independent observer preflight unavailable; original child never launched'
  }
  Start-Sleep -Milliseconds 50
 }
 $preflight=Get-Content -Raw -LiteralPath $preflightPath | ConvertFrom-Json
 if ($clock.ElapsedMilliseconds -ge 30000 -or $observer.HasExited -or !$preflight.retained_launcher_handle -or $preflight.launcher_pid -ne $intent.launcher_pid -or $preflight.launcher_creation_utc -cne $intent.launcher_creation_utc -or $preflight.launcher_session -ne $intent.launcher_session -or $preflight.source -cne $ExpectedSource -or $preflight.image_path -cne $exe -or $preflight.exe_sha256 -ne $exeHash -or $preflight.observer_sha256 -ne $observerHash -or $preflight.observer_pid -ne $observer.Id -or $preflight.observer_creation_utc -cne $observer.StartTime.ToUniversalTime().ToString('o')) {
  $result.native_protocol='observer-preflight-unestablished'
  throw 'Independent observer preflight identity mismatch; original child never launched'
 }
 $result.observer_preflight='passed'
 $result.observer_preflight_elapsed_ms=$clock.ElapsedMilliseconds
 $childClock=[Diagnostics.Stopwatch]::StartNew()
 if (!$process.Start()) { throw 'Original child launch did not create a process' }
 $started=$true
 # The reader is still blocked on its inherited stdin readiness gate.
 # Refuse release if this exact original process cannot be contained.
 [AllAloudPrivateFixtureJobV1]::Attach($job,$process.Handle)
 $result.job_active_before_release=[AllAloudPrivateFixtureJobV1]::Active($job)
 if ($result.job_active_before_release -ne 1 -or $process.HasExited) { throw 'Original private job admission unestablished' }
 $result.job_containment='assigned-before-release'
 $stdoutCopy=$process.StandardOutput.BaseStream.CopyToAsync($stdoutFile)
 $stderrCopy=$process.StandardError.BaseStream.CopyToAsync($stderrFile)
 $launch=[ordered]@{pid=$process.Id;creation_utc=$process.StartTime.ToUniversalTime().ToString('o');launcher_pid=$intent.launcher_pid;launcher_creation_utc=$intent.launcher_creation_utc;launcher_session=$intent.launcher_session;image_path=$exe;exe_sha256=$exeHash}
 $launchPath=Join-Path $evidence 'launch-receipt.json'
 $partial=$launchPath+'.partial'
 $launch | ConvertTo-Json | Set-Content -Encoding utf8 -LiteralPath $partial
 [IO.File]::Move($partial,$launchPath)
 $readyPath=Join-Path $evidence 'observer-ready.json'
 while (!(Test-Path -LiteralPath $readyPath)) {
  if ($childClock.ElapsedMilliseconds -ge 15000 -or $observer.HasExited -or $process.HasExited) {
   $result.native_protocol='observer-readiness-unestablished'
   throw 'Independent original live-handle readiness unestablished; speech never released'
  }
  Start-Sleep -Milliseconds 50
 }
 $ready=Get-Content -Raw -LiteralPath $readyPath | ConvertFrom-Json
 if ($childClock.ElapsedMilliseconds -ge 15000 -or $observer.HasExited -or $process.HasExited -or !$ready.retained_original_handle -or $ready.pid -ne $launch.pid -or $ready.creation_utc -cne $launch.creation_utc -or $ready.launcher_pid -ne $launch.launcher_pid -or $ready.launcher_creation_utc -cne $launch.launcher_creation_utc -or $ready.launcher_session -ne $launch.launcher_session -or $ready.image_path -cne $exe -or $ready.exe_sha256 -ne $exeHash -or $ready.observer_pid -ne $observer.Id -or $ready.observer_creation_utc -cne $observer.StartTime.ToUniversalTime().ToString('o')) {
  $result.native_protocol='observer-readiness-unestablished'
  throw 'Independent live-handle identity mismatch; speech never released'
 }
 $result.child_readiness_elapsed_ms=$childClock.ElapsedMilliseconds
 $result.independent_observer='retained-original-handle'
 # Write fixed ASCII bytes directly to the inherited anonymous pipe,
 # not through PowerShell's overload binder or console text encoding.
 # Framework may already have emitted a single UTF8 preamble.
 $gateText=if ($ordinary) {'AllAloud-portable-supervised-v1'} else {'AllAloud-native-reading-supervised-v1'}
 $gateBytes=[Text.Encoding]::ASCII.GetBytes($gateText+[char]10)
 $gate=$process.StandardInput
 $gate.BaseStream.Write($gateBytes,0,$gateBytes.Length)
 $gate.BaseStream.Flush()
 $gate.Close()
 $result.supervisor_release_utc=[DateTime]::UtcNow.ToString('o')
 $modalDeadline=90000
 $modalReceipt=$null
 $modalPath=Join-Path $evidence 'settings-modal-ready.json'
 function Read-ModalReceipt {
  $file=Get-Item -LiteralPath $modalPath
  if ($file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $file.Length -gt 4096) { throw 'Settings-only modal receipt identity refused' }
  $r=Get-Content -Raw -LiteralPath $file.FullName | ConvertFrom-Json
  $u=Get-Content -Raw -LiteralPath (Join-Path $evidence 'ui-ready.json') | ConvertFrom-Json
  if ($r.reader_pid -ne $launch.pid -or $r.reader_creation_utc -cne $launch.creation_utc -or $r.observer_pid -ne $observer.Id -or $r.ui_pid -ne $u.pid -or $r.ui_creation_filetime -cne $u.creation_filetime -or $u.reader_pid -ne $launch.pid -or !$u.retained_original_handle -or $r.slot_start_utc -cne $intent.slot_start_utc -or ($r.slot_elapsed_ms -isnot [int] -and $r.slot_elapsed_ms -isnot [long]) -or $r.slot_elapsed_ms -lt 0 -or $r.slot_elapsed_ms -ge 90000 -or $r.deadline_slot_ms -ne ($r.slot_elapsed_ms+300000) -or $r.deadline_slot_ms -gt 390000) { throw 'Settings-only modal receipt mismatch' }
  return $r
 }
 while (!$process.WaitForExit(100)) {
  if ($observer.HasExited -and !$process.HasExited) {
   $result.native_protocol='observer-lost-unestablished-drain'
   throw 'Independent observer exited before original child; retire exact child'
  }
  if ($settingsOnly -and $null -eq $modalReceipt -and (Test-Path -LiteralPath $modalPath)) {
   $modalReceipt=Read-ModalReceipt
   $modalDeadline=$modalReceipt.deadline_slot_ms
   Write-Host 'Settings Center confirmed. A separate five-minute interaction allowance is active.'
  }
  if ($clock.ElapsedMilliseconds -ge $modalDeadline) {
   $result.native_protocol='deadline-unestablished-drain'
   $process.Kill()
   if (!$process.WaitForExit(2000)) { throw 'Emergency termination unestablished; stop test slot' }
   throw 'Outer deadline; forced termination is not native drain evidence'
  }
 }
 if (!$observer.WaitForExit(2000)) { throw 'Independent observer finalization unestablished' }
 $observed=Get-Content -Raw -LiteralPath (Join-Path $evidence 'observer-finish.json') | ConvertFrom-Json
 if ($observed.forced) {
  $result.native_protocol='deadline-unestablished-drain'
  throw 'Independent observer forced termination; no native drain proof'
 }
 if ($observer.ExitCode -ne 0 -or $observed.status -cne 'observed-original-exit' -or $observed.pid -ne $launch.pid -or $observed.creation_utc -cne $launch.creation_utc -or $observed.image_path -cne $exe -or $observed.exe_sha256 -ne $exeHash -or $observed.observer_pid -ne $observer.Id -or $observed.exit_code -ne $process.ExitCode) { throw 'Independent original exit observation mismatch' }
 if ($modalCase) {
  $uiLaunch=Get-Content -Raw -LiteralPath (Join-Path $evidence 'ui-launch.json') | ConvertFrom-Json
  $uiReady=Get-Content -Raw -LiteralPath (Join-Path $evidence 'ui-ready.json') | ConvertFrom-Json
  if ($uiLaunch.reader_pid -ne $launch.pid -or $uiReady.reader_pid -ne $launch.pid -or $uiLaunch.pid -ne $uiReady.pid -or $uiLaunch.creation_filetime -cne $uiReady.creation_filetime -or !$uiReady.retained_original_handle -or $observed.ui_pid -ne $uiLaunch.pid -or $observed.ui_creation_filetime -cne $uiLaunch.creation_filetime -or $observed.ui_exit_code -ne 0 -or $observed.ui_forced -or $observed.ui_executable_sha256 -ne $ExpectedUiSha256) { throw 'Original UI helper independent exit unestablished' }
  $result.ui_cleanup='original-clean-exit-observed'
 }
 if ($settingsOnly) {
  $finalModal=Read-ModalReceipt
  if ($null -ne $modalReceipt -and ($finalModal.slot_elapsed_ms -ne $modalReceipt.slot_elapsed_ms -or $finalModal.deadline_slot_ms -ne $modalReceipt.deadline_slot_ms)) { throw 'Original modal receipt changed' }
  $modalReceipt=$finalModal
  if ($observed.modal_deadline_slot_ms -ne $modalReceipt.deadline_slot_ms -or $observed.modal_slot_elapsed_ms -ne $modalReceipt.slot_elapsed_ms) { throw 'Independent modal deadline receipt mismatch' }
  $result.modal_deadline_slot_ms=$modalReceipt.deadline_slot_ms
  if (($observed.modal_exit_slot_ms -isnot [int] -and $observed.modal_exit_slot_ms -isnot [long]) -or $observed.modal_exit_slot_ms -lt $modalReceipt.slot_elapsed_ms -or $observed.modal_exit_slot_ms -gt $modalReceipt.deadline_slot_ms) { throw 'Original settings-only exit outside bounded modal slot' }
  $result.modal_slot_elapsed_ms=$modalReceipt.slot_elapsed_ms
  $result.modal_exit_slot_ms=$observed.modal_exit_slot_ms
 }
 $result.independent_observer='original-exit-observed'
 $exitCode=$process.ExitCode
 if ($null -eq $exitCode) { throw 'Original native process exit code unavailable' }
 $result.exit_code=$exitCode
 $jobClock=[Diagnostics.Stopwatch]::StartNew()
 $active=[AllAloudPrivateFixtureJobV1]::Active($job)
 while ($active -ne 0 -and $jobClock.ElapsedMilliseconds -lt 2000) {
  Start-Sleep -Milliseconds 20
  $active=[AllAloudPrivateFixtureJobV1]::Active($job)
 }
 $result.job_active_after_reader_exit=$active
 if ($active -ne 0) {
  $result.native_protocol='fixture-process-drain-unestablished'
  throw "Private fixture descendants remain; native exit code: $exitCode; no successful qualification"
 }
 $result.job_drain='observed-empty'
 if (![Threading.Tasks.Task]::WaitAll([Threading.Tasks.Task[]]@($stdoutCopy,$stderrCopy),2000)) {
  $result.native_protocol='log-drain-unestablished'
  throw "Original redirected logs did not close; native exit code: $exitCode; no successful qualification"
 }
 $result.log_drain='passed'
 if ($exitCode -ne 0) { throw "Native qualification failed: $exitCode" }
 $result.native_protocol='fixture-cleanup-unestablished'
 if (@(Get-ChildItem -LiteralPath $observerTemp -Force).Count -ne 0) { throw 'Private observer resources remain; review before another test' }
 $result.fixture_scratch_cleanup=Retire-PrivateSqliteScratch $fixtureRoot $fixtureCreated
 if (@(Get-ChildItem -LiteralPath $fixtureRoot -Force).Count -ne 0) { throw 'Private fixture resources remain; review before another test' }
 if ($ordinary) {
  $result.profile_unchanged=((Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $settings 'settings.toml')).Hash -eq $profileHash -and @(Get-ChildItem -LiteralPath $settings -Force).Count -eq 1)
  if (!$result.profile_unchanged) { throw 'Private isolated portable profile changed' }
 }
 $result.native_protocol='passed-process-pending-independent-review'
} finally {
 try {
  try {
   if ($null -ne $process -and $started -and !$process.HasExited) {
    if ($result.native_protocol -eq 'failed-or-blocked') { $result.native_protocol='emergency-termination-unestablished-drain' }
    $process.Kill()
    if (!$process.WaitForExit(2000)) { throw 'Emergency termination unestablished; stop test slot' }
   }
  } finally {
   if ($null -ne $job) {
    try {
     if ([AllAloudPrivateFixtureJobV1]::Active($job) -ne 0) {
      # Forced retirement is a failure receipt, never native drain proof.
      $result.job_emergency_retirement='unestablished'
      [AllAloudPrivateFixtureJobV1]::Retire($job)
      $jobClock=[Diagnostics.Stopwatch]::StartNew()
      while ([AllAloudPrivateFixtureJobV1]::Active($job) -ne 0 -and $jobClock.ElapsedMilliseconds -lt 2000) { Start-Sleep -Milliseconds 20 }
      if ([AllAloudPrivateFixtureJobV1]::Active($job) -eq 0) { $result.job_emergency_retirement='observed-empty' }
     }
    } catch {
     $result.job_emergency_retirement='unestablished'
    } finally {
     # KILL_ON_JOB_CLOSE also covers unexpected supervisor exit.
     $job.Dispose()
     $job=$null
    }
   }
  }
  if ($null -ne $process) {
   if ($null -ne $stdoutCopy -and $null -ne $stderrCopy -and $result.log_drain -ne 'passed') {
    try {
     if ([Threading.Tasks.Task]::WaitAll([Threading.Tasks.Task[]]@($stdoutCopy,$stderrCopy),2000)) {
      $result.log_drain='passed'
     } else { $result.log_drain='unestablished' }
    } catch { $result.log_drain='unestablished' }
   }
   $process.Dispose()
  }
 } finally {
  if ($null -ne $observer) {
   try {
    if ($observerStarted -and !$observer.WaitForExit(2000)) {
     $observer.Kill()
     if (!$observer.WaitForExit(2000)) { $result.observer_finalization='unestablished' }
     else { $result.observer_finalization='forced' }
    }
   } finally { $observer.Dispose() }
  }
  if ($null -ne $stdoutFile) { $stdoutFile.Dispose() }
  if ($null -ne $stderrFile) { $stderrFile.Dispose() }
  $result.end_utc=[DateTime]::UtcNow.ToString('o')
  $result | ConvertTo-Json -Depth 4 | Set-Content -Encoding utf8 -LiteralPath (Join-Path $evidence 'run-manifest.json')
 }
}
