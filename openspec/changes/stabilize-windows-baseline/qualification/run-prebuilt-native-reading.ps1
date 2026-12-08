# D0-coordinated private test only. No build/install/settings changes.
[CmdletBinding()]
param(
 [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{40}$')][string]$ExpectedSource,
 [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedExeSha256,
 [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedRunnerSha256,
 [Parameter(Mandatory)][ValidateSet('x64','arm64')][string]$Architecture,
 [Parameter(Mandatory)][ValidateSet('completion','interruption')][string]$Case,
 [Parameter(Mandatory)][ValidateSet('edge')][string]$Browser,
 [Parameter(Mandatory)][string]$EvidenceDirectory,
 [Parameter(Mandatory)][switch]$AuthorizedTestSlot
)
$ErrorActionPreference='Stop'
if (!$AuthorizedTestSlot) { throw 'D0-coordinated authorized test slot required' }
if (![Environment]::UserInteractive -or [Diagnostics.Process]::GetCurrentProcess().SessionId -eq 0) { throw 'Interactive session required' }
# PSReadLine 2.0.0 in an interactive PS5.1 console defines a conflicting
# RuntimeInformation type with no architecture properties. Bind the actual
# .NET Framework assembly, never the unqualified PowerShell type cache.
if ($PSVersionTable.PSVersion.Major -ne 5 -or $PSVersionTable.PSVersion.Minor -ne 1) { throw 'Exact native Windows PowerShell 5.1 required' }
if ([System.Runtime.InteropServices.RuntimeInformation, mscorlib]::OSArchitecture.ToString().ToLowerInvariant() -ne $Architecture -or [System.Runtime.InteropServices.RuntimeInformation, mscorlib]::ProcessArchitecture.ToString().ToLowerInvariant() -ne $Architecture) { throw 'Native Windows and PowerShell architecture required' }
$m=Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'build-manifest.json') | ConvertFrom-Json
$target=if ($Architecture -eq 'arm64') {'aarch64-pc-windows-msvc'} else {'x86_64-pc-windows-msvc'}
$exe=Join-Path $PSScriptRoot 'okur.exe'
$exeHash=(Get-FileHash -Algorithm SHA256 -LiteralPath $exe).Hash
$runnerHash=(Get-FileHash -Algorithm SHA256 -LiteralPath $PSCommandPath).Hash
if ($m.source -cne $ExpectedSource -or $m.target -cne $target -or $m.architecture -cne $Architecture -or $m.build -cne 'passed' -or $m.source_gates -cne 'passed' -or $m.native_execution -cne 'not-run' -or $m.browser -cne $Browser -or $m.browser_native_tests -cne 'passed' -or $exeHash -ne $ExpectedExeSha256 -or $exeHash -ne $m.executable_sha256 -or $runnerHash -ne $ExpectedRunnerSha256 -or $runnerHash -ne $m.runner_sha256) { throw 'Artifact identity mismatch' }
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
$evidence=[IO.Path]::GetFullPath($EvidenceDirectory)
if (Test-Path -LiteralPath $evidence) { throw 'New private evidence directory required' }
[void](New-Item -ItemType Directory -Path $evidence)
$fixtureRoot=Join-Path $evidence 'fixture-temp'
[void](New-Item -ItemType Directory -Path $fixtureRoot)
$oldTemp=$env:TEMP
$oldTmp=$env:TMP
$result=[ordered]@{source=$ExpectedSource;target=$target;case=$Case;browser=$Browser;executable_sha256=$exeHash;runner_sha256=$runnerHash;start_utc=[DateTime]::UtcNow.ToString('o');native_protocol='failed-or-blocked';acoustic='requires-independent-witness';physical_input='not-tested';coexistence='not-tested';rollback='not-tested'}
$process=$null
$started=$false
$stdoutFile=$null
$stderrFile=$null
$stdoutCopy=$null
$stderrCopy=$null
try {
 $env:TEMP=$fixtureRoot
 $env:TMP=$fixtureRoot
 $arguments=@('qualify-native-reading','--render-endpoint','--edge')
 if ($Case -eq 'interruption') {$arguments+='--interrupt-after-start'}
 Write-Host 'Private synthetic test. Ctrl+C in this console requests cooperative stop after host attachment. D0 must have independent emergency stop ready.'
 # Own the native process handle from creation. Windows PowerShell
 # 5.1 Start-Process -PassThru can return a null ExitCode even after
 # WaitForExit; opening a handle later races a fast child exit.
 $stdoutFile=[IO.File]::Open((Join-Path $evidence 'stdout.txt'),[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::Read)
 $stderrFile=[IO.File]::Open((Join-Path $evidence 'stderr.txt'),[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::Read)
 $info=[Diagnostics.ProcessStartInfo]::new()
 $info.FileName=$exe
 # Arguments are the fixed synthetic flags above, not user-supplied text.
 $info.Arguments=$arguments -join ' '
 $info.WorkingDirectory=$evidence
 $info.UseShellExecute=$false
 $info.CreateNoWindow=$false
 $info.RedirectStandardOutput=$true
 $info.RedirectStandardError=$true
 $process=[Diagnostics.Process]::new()
 $process.StartInfo=$info
 if (!$process.Start()) { throw 'Original child launch did not create a process' }
 $started=$true
 # Drain both pipes concurrently; never block on a full stderr pipe.
 $stdoutCopy=$process.StandardOutput.BaseStream.CopyToAsync($stdoutFile)
 $stderrCopy=$process.StandardError.BaseStream.CopyToAsync($stderrFile)
 # Private live identity for the independent D0 emergency-stop observer.
 # The observer must verify the actual live image/session and retain its
 # own original handle; this receipt alone is not a stop or drain proof.
 [ordered]@{pid=$process.Id;creation_utc=$process.StartTime.ToUniversalTime().ToString('o');launcher_session=[Diagnostics.Process]::GetCurrentProcess().SessionId;image_path=$exe;exe_sha256=$exeHash} |
  ConvertTo-Json | Set-Content -Encoding utf8 -LiteralPath (Join-Path $evidence 'launch-receipt.json')
 if (!$process.WaitForExit(90000)) {
  $result.native_protocol='deadline-unestablished-drain'
  $process.Kill()
  if (!$process.WaitForExit(2000)) { throw 'Emergency termination unestablished; stop test slot' }
  throw 'Outer deadline; forced termination is not native drain evidence'
 }
 $exitCode=$process.ExitCode
 if ($null -eq $exitCode) { throw 'Original native process exit code unavailable' }
 $result.exit_code=$exitCode
 if (![Threading.Tasks.Task]::WaitAll([Threading.Tasks.Task[]]@($stdoutCopy,$stderrCopy),2000)) {
  $result.native_protocol='log-drain-unestablished'
  throw 'Original redirected logs did not close; no successful qualification'
 }
 $result.log_drain='passed'
 if ($exitCode -ne 0) { throw "Native qualification failed: $exitCode" }
 if (@(Get-ChildItem -LiteralPath $fixtureRoot -Force).Count -ne 0) {
  $result.native_protocol='fixture-cleanup-unestablished'
  throw 'Private fixture resources remain; review before another test'
 }
 $result.native_protocol='passed-process-pending-independent-review'
} finally {
 try {
  if ($null -ne $process) {
   if ($started -and !$process.HasExited) {
    $result.native_protocol='emergency-termination-unestablished-drain'
    $process.Kill()
    if (!$process.WaitForExit(2000)) { throw 'Emergency termination unestablished; stop test slot' }
   }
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
  if ($null -ne $stdoutFile) { $stdoutFile.Dispose() }
  if ($null -ne $stderrFile) { $stderrFile.Dispose() }
  $env:TEMP=$oldTemp
  $env:TMP=$oldTmp
  $result.end_utc=[DateTime]::UtcNow.ToString('o')
  $result | ConvertTo-Json -Depth 4 | Set-Content -Encoding utf8 -LiteralPath (Join-Path $evidence 'run-manifest.json')
 }
}
