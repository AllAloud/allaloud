# Hosted current-user native helper only. No reader, global input, or speech.
param(
 [Parameter(Mandatory)][string]$Executable,
 [Parameter(Mandatory)][string]$ReceiptPath,
 [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{40}$')][string]$ExpectedSource,
 [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedUiSha256,
 [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedTestSha256,
 [Parameter(Mandatory)][ValidateSet('arm64','x64')][string]$Architecture,
 [Parameter(Mandatory)][switch]$AuthorizedDiagnostic
)
$ErrorActionPreference='Stop'
if (!$AuthorizedDiagnostic) { throw 'Explicit exact helper diagnostic slot required' }
if (![Environment]::UserInteractive -or [Diagnostics.Process]::GetCurrentProcess().SessionId -eq 0) { throw 'Interactive native helper session required' }
if ($PSVersionTable.PSEdition -eq 'Desktop') {
 $osArchitecture=[System.Runtime.InteropServices.RuntimeInformation, mscorlib]::OSArchitecture.ToString()
 $processArchitecture=[System.Runtime.InteropServices.RuntimeInformation, mscorlib]::ProcessArchitecture.ToString()
} else {
 $osArchitecture=[System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
 $processArchitecture=[System.Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture.ToString()
}
if ($osArchitecture.ToLowerInvariant() -ne $Architecture -or $processArchitecture.ToLowerInvariant() -ne $Architecture) { throw 'Exact native helper architecture required' }
if (Test-Path -LiteralPath $ReceiptPath) { throw 'New diagnostic receipt required' }
$exe=(Resolve-Path -LiteralPath $Executable).Path
if ([IO.Path]::GetFileName($exe) -cne 'okur-ui.exe' -or ((Get-Item -LiteralPath $exe).Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Original ordinary UI helper required' }
if ((Get-FileHash -Algorithm SHA256 -LiteralPath $exe).Hash -ne $ExpectedUiSha256 -or (Get-FileHash -Algorithm SHA256 -LiteralPath $PSCommandPath).Hash -ne $ExpectedTestSha256) { throw 'Original helper/test digest mismatch' }
$pe=[IO.File]::OpenRead($exe)
$binary=[IO.BinaryReader]::new($pe)
try {
 if ($binary.ReadUInt16() -ne 0x5a4d) { throw 'UI MZ header missing' }
 $pe.Position=0x3c
 $offset=$binary.ReadUInt32()
 if ($offset -gt $pe.Length-6) { throw 'UI PE offset invalid' }
 $pe.Position=$offset
 $machine=if ($Architecture -eq 'arm64') {0xaa64} else {0x8664}
 if ($binary.ReadUInt32() -ne 0x4550 -or $binary.ReadUInt16() -ne $machine) { throw 'UI PE architecture mismatch' }
} finally { $binary.Dispose() }

# Query the actual retained creation handle, not the loader's module
# enumeration (MainModule can be unavailable during early initialization).
# Compile before creating the helper; do not spend its lifetime loading
# the interop implementation. No PID reopen or fallback identity.
if (-not ('AllAloud.PrivateHelperImageV1' -as [type])) {
 Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
namespace AllAloud {
 public static class PrivateHelperImageV1 {
  [DllImport("kernel32.dll", CharSet=CharSet.Unicode, ExactSpelling=true, SetLastError=true)]
  [return:MarshalAs(UnmanagedType.Bool)]
  public static extern bool QueryFullProcessImageNameW(IntPtr process, uint flags, StringBuilder path, ref uint length);
 }
}
'@
}
function Confirm-OriginalHelperImage([IntPtr]$Handle,[string]$ExpectedPath) {
 if ($Handle -eq [IntPtr]::Zero) { throw 'Original helper handle absent' }
 $path=[Text.StringBuilder]::new(32768)
 [uint32]$length=$path.Capacity
 if (![AllAloud.PrivateHelperImageV1]::QueryFullProcessImageNameW($Handle,0,$path,[ref]$length)) {
  $code=[Runtime.InteropServices.Marshal]::GetLastWin32Error()
  throw ('Original retained helper image query failed: Win32 '+$code)
 }
 if ($length -eq 0 -or $length -ge $path.Capacity -or $path.ToString() -ine $ExpectedPath) {
  throw 'Original retained helper image mismatch'
 }
}
$info=[Diagnostics.ProcessStartInfo]::new()
$info.FileName=$exe
$info.UseShellExecute=$false
$info.RedirectStandardInput=$true
$info.RedirectStandardOutput=$true
$info.RedirectStandardError=$true
if ($PSVersionTable.PSEdition -ne 'Desktop') { $info.StandardInputEncoding=[Text.UTF8Encoding]::new($false) }
$info.StandardOutputEncoding=[Text.UTF8Encoding]::new($false)
$info.StandardErrorEncoding=[Text.UTF8Encoding]::new($false)
$helper=[Diagnostics.Process]::Start($info)
$stderr=$null
$record=[ordered]@{source=$ExpectedSource;architecture=$Architecture;ui_executable_sha256=$ExpectedUiSha256;test_sha256=$ExpectedTestSha256;session=[Diagnostics.Process]::GetCurrentProcess().SessionId;ps_version=$PSVersionTable.PSVersion.ToString();creation_utc=$helper.StartTime.ToUniversalTime().ToString('o');classification='native synthetic dialog protocol only; no reader, keyboard or acoustic claim';pid=$helper.Id;shown=$false;clean_exit=$false;stdout_eof=$false;stderr_eof=$false;forced=$false;exit_code=$null}
try {
 $stderr=$helper.StandardError.ReadToEndAsync()
 $record.identity_check='original-handle-unverified'
 $originalHandle=$helper.Handle
 if ($helper.HasExited) { throw 'Original helper exited before identity verification' }
 if ($originalHandle -eq [IntPtr]::Zero) { throw 'Original helper handle absent' }
 if ($helper.SessionId -ne $record.session) { throw 'Original helper session mismatch' }
 $record.identity_check='original-session-verified'
 Confirm-OriginalHelperImage $originalHandle $exe
 if ($helper.HasExited -or $helper.Handle -ne $originalHandle -or $helper.StartTime.ToUniversalTime().ToString('o') -cne $record.creation_utc) { throw 'Original helper identity changed before protocol release' }
 $record.identity_check='retained-original-handle-image-verified'
 if ($helper.StandardInput.Encoding.GetPreamble().Length -ne 0) { throw 'Unexpected original helper input preamble; no dialog released' }
 function Send-FixedDialog([string]$Message) {
  if ($Message -match '[^\x20-\x7e]') { throw 'Only fixed ASCII dialog protocol permitted' }
  $bytes=[Text.Encoding]::ASCII.GetBytes($Message+[char]10)
  $helper.StandardInput.BaseStream.Write($bytes,0,$bytes.Length)
  $helper.StandardInput.BaseStream.Flush()
 }

 $dialog=[ordered]@{type='dialog_show';dialog=[ordered]@{id=4701;title='AllAloud private native helper qualification';controls=@(
  @{id='voice';label='Voice';kind=@{kind='choice';options=@('Synthetic one','Synthetic two');selected=0};enabled=$true},
  @{id='rate';label='Rate';kind=@{kind='slider';min=-10;max=10;value=0};enabled=$true},
  @{id='ok';label='OK';kind=@{kind='button';default=$true};enabled=$true}
 )}}
 Send-FixedDialog ($dialog | ConvertTo-Json -Depth 8 -Compress)
 $clock=[Diagnostics.Stopwatch]::StartNew()
 $limit=10000
 for ($count=0; $count -lt 16; $count++) {
  $line=$helper.StandardOutput.ReadLineAsync()
  if (!$line.Wait([Math]::Max(0,$limit-[int]$clock.ElapsedMilliseconds)) -or $null -eq $line.Result) { throw 'Original native DialogShown missing' }
  $message=$line.Result | ConvertFrom-Json
  if ($message.type -ceq 'dialog_shown' -and $message.id -eq 4701) {
   if ($helper.HasExited) { throw 'Original native dialog helper exited prematurely' }
   $record.shown=$true
   break
  }
  if ($message.type -cne 'dialog_changed' -or $message.id -ne 4701) { throw 'Unexpected original native dialog event' }
 }
 if (!$record.shown) { throw 'Original native DialogShown not established' }
 Send-FixedDialog '{"type":"dialog_close","id":4701}'
 $helper.StandardInput.Close()
 $stdout=$helper.StandardOutput.ReadToEndAsync()
 if (!$helper.WaitForExit(10000)) { throw 'Original native helper close deadline' }
 $record.exit_code=$helper.ExitCode
 $record.stdout_eof=$stdout.Wait(2000)
 $record.stderr_eof=$stderr.Wait(2000)
 if ($record.exit_code -ne 0 -or !$record.stdout_eof -or !$record.stderr_eof) { throw 'Original native helper exit/pipe closure missing' }
 $record.clean_exit=$true
} finally {
 try {
  if (!$helper.HasExited) {
   # No successful receipt on this path, even if closing the original
   # pipe lets an unshown helper exit normally.
   $record.original_window_present_at_failure=($helper.MainWindowHandle -ne [IntPtr]::Zero)
   try { $helper.StandardInput.Close() } catch {}
   if (!$helper.WaitForExit(2000)) {
    $record.forced=$true
    $helper.Kill()
    $record.forced_exit_observed=$helper.WaitForExit(2000)
   }
  }
  if ($helper.HasExited) { $record.observed_exit_code=$helper.ExitCode }
  if ($null -ne $stderr -and $stderr.Wait(2000)) {
   # Only this fixed synthetic helper's diagnostics, never general desktop data.
   $record.helper_diagnostic=$stderr.Result.Substring(0,[Math]::Min(4096,$stderr.Result.Length))
  }
 } finally {
  $helper.Dispose()
  $record | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $ReceiptPath -Encoding utf8
 }
}
if ($record.identity_check -cne 'retained-original-handle-image-verified' -or !$record.shown -or !$record.clean_exit -or $record.forced) { throw 'Native dialog protocol qualification incomplete' }
