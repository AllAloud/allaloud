# D0-coordinated private test only. No build/install/settings changes.
[CmdletBinding()]
param(
 [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{40}$')][string]$ExpectedSource,
 [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedExeSha256,
 [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedRunnerSha256,
 [Parameter(Mandatory)][ValidateSet('x64','arm64')][string]$Architecture,
 [Parameter(Mandatory)][ValidateSet('completion','interruption')][string]$Case,
 [Parameter(Mandatory)][string]$EvidenceDirectory,
 [Parameter(Mandatory)][switch]$AuthorizedTestSlot
)
$ErrorActionPreference='Stop'
if (!$AuthorizedTestSlot) { throw 'D0-coordinated authorized test slot required' }
if (![Environment]::UserInteractive -or [Diagnostics.Process]::GetCurrentProcess().SessionId -eq 0) { throw 'Interactive session required' }
if ([Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString().ToLowerInvariant() -ne $Architecture -or [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture.ToString().ToLowerInvariant() -ne $Architecture) { throw 'Native Windows and PowerShell architecture required' }
$m=Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'build-manifest.json') | ConvertFrom-Json
$target=if ($Architecture -eq 'arm64') {'aarch64-pc-windows-msvc'} else {'x86_64-pc-windows-msvc'}
$exe=Join-Path $PSScriptRoot 'okur.exe'
$exeHash=(Get-FileHash -Algorithm SHA256 -LiteralPath $exe).Hash
$runnerHash=(Get-FileHash -Algorithm SHA256 -LiteralPath $PSCommandPath).Hash
if ($m.source -cne $ExpectedSource -or $m.target -cne $target -or $m.architecture -cne $Architecture -or $m.build -cne 'passed' -or $m.source_gates -cne 'passed' -or $m.native_execution -cne 'not-run' -or $exeHash -ne $ExpectedExeSha256 -or $exeHash -ne $m.executable_sha256 -or $runnerHash -ne $ExpectedRunnerSha256 -or $runnerHash -ne $m.runner_sha256) { throw 'Artifact identity mismatch' }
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
$result=[ordered]@{source=$ExpectedSource;target=$target;case=$Case;executable_sha256=$exeHash;runner_sha256=$runnerHash;start_utc=[DateTime]::UtcNow.ToString('o');native_protocol='failed-or-blocked';acoustic='requires-independent-witness';physical_input='not-tested';coexistence='not-tested';rollback='not-tested'}
$process=$null
try {
 $env:TEMP=$fixtureRoot
 $env:TMP=$fixtureRoot
 $arguments=@('qualify-native-reading','--render-endpoint')
 if ($Case -eq 'interruption') {$arguments+='--interrupt-after-start'}
 Write-Host 'Private synthetic test. Ctrl+C in this console requests cooperative stop after host attachment. D0 must have independent emergency stop ready.'
 $options=@{FilePath=$exe;ArgumentList=$arguments;WorkingDirectory=$evidence;NoNewWindow=$true;PassThru=$true;RedirectStandardOutput=(Join-Path $evidence 'stdout.txt');RedirectStandardError=(Join-Path $evidence 'stderr.txt')}
 $process=Start-Process @options
 if (!$process.WaitForExit(90000)) {
  $result.native_protocol='deadline-unestablished-drain'
  $process.Kill()
  if (!$process.WaitForExit(2000)) { throw 'Emergency termination unestablished; stop test slot' }
  throw 'Outer deadline; forced termination is not native drain evidence'
 }
 $result.exit_code=$process.ExitCode
 if ($process.ExitCode -ne 0) { throw "Native qualification failed: $($process.ExitCode)" }
 if (@(Get-ChildItem -LiteralPath $fixtureRoot -Force).Count -ne 0) {
  $result.native_protocol='fixture-cleanup-unestablished'
  throw 'Private fixture resources remain; review before another test'
 }
 $result.native_protocol='passed-process-pending-independent-review'
} finally {
 try {
  if ($null -ne $process) {
   if (!$process.HasExited) {
    $result.native_protocol='emergency-termination-unestablished-drain'
    $process.Kill()
    [void]$process.WaitForExit(2000)
   }
   $process.Dispose()
  }
 } finally {
  $env:TEMP=$oldTemp
  $env:TMP=$oldTmp
  $result.end_utc=[DateTime]::UtcNow.ToString('o')
  $result | ConvertTo-Json -Depth 4 | Set-Content -Encoding utf8 -LiteralPath (Join-Path $evidence 'run-manifest.json')
 }
}
