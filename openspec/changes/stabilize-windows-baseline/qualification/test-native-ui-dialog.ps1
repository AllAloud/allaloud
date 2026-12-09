# Hosted current-user native helper only. No reader, global input, or speech.
param([Parameter(Mandatory)][string]$Executable,[Parameter(Mandatory)][string]$ReceiptPath)
$ErrorActionPreference='Stop'
$exe=(Resolve-Path -LiteralPath $Executable).Path
$info=[Diagnostics.ProcessStartInfo]::new()
$info.FileName=$exe
$info.UseShellExecute=$false
$info.RedirectStandardInput=$true
$info.RedirectStandardOutput=$true
$info.RedirectStandardError=$true
$info.StandardInputEncoding=[Text.UTF8Encoding]::new($false)
$info.StandardOutputEncoding=[Text.UTF8Encoding]::new($false)
$info.StandardErrorEncoding=[Text.UTF8Encoding]::new($false)
$helper=[Diagnostics.Process]::Start($info)
$stderr=$null
$record=[ordered]@{classification='native synthetic dialog protocol only; no reader, keyboard or acoustic claim';pid=$helper.Id;shown=$false;clean_exit=$false;stdout_eof=$false;stderr_eof=$false;forced=$false;exit_code=$null}
try {
 $stderr=$helper.StandardError.ReadToEndAsync()
 $dialog=[ordered]@{type='dialog_show';dialog=[ordered]@{id=4701;title='AllAloud private native helper qualification';controls=@(
  @{id='voice';label='Voice';kind=@{kind='choice';options=@('Synthetic one','Synthetic two');selected=0};enabled=$true},
  @{id='rate';label='Rate';kind=@{kind='slider';min=-10;max=10;value=0};enabled=$true},
  @{id='ok';label='OK';kind=@{kind='button';default=$true};enabled=$true}
 )}}
 $helper.StandardInput.WriteLine(($dialog | ConvertTo-Json -Depth 8 -Compress))
 $helper.StandardInput.Flush()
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
 $helper.StandardInput.WriteLine('{"type":"dialog_close","id":4701}')
 $helper.StandardInput.Flush()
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
if (!$record.shown -or !$record.clean_exit -or $record.forced) { throw 'Native dialog protocol qualification incomplete' }
