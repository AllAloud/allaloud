#Requires -Version 7.0
<#
.SYNOPSIS
  Benign native preflight; never starts the screen reader, installs software,
  acquires accessibility content, hooks input, or changes the SPI flag.
  Run only on the authorized ordinary interactive Windows test desktop.
#>
param(
    [Parameter(Mandatory)][string]$Executable,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-fA-F]{64}$')][string]$ExpectedSha256
)
$ErrorActionPreference = 'Stop'
if (-not $IsWindows) { throw 'Native Windows preflight only.' }
$exe = (Resolve-Path -LiteralPath $Executable).ProviderPath
$actual = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
if ($actual -ne $ExpectedSha256) { throw 'Executable SHA-256 mismatch.' }

# Read-only oracle, not a setter. The application itself never queries the flag.
Add-Type -TypeDefinition @'
using System.Runtime.InteropServices;
public static class PreviewReadOnlySpi {
    [DllImport("user32.dll", SetLastError = true)]
    public static extern bool SystemParametersInfoW(uint action, uint parameter, out int value, uint flags);
}
'@
function Get-ReaderFlag {
    $value = 0
    if (-not [PreviewReadOnlySpi]::SystemParametersInfoW(0x46, 0, [ref]$value, 0)) {
        throw 'Read-only SPI_GETSCREENREADER unavailable.'
    }
    return $value -ne 0
}

$owned = [System.Collections.Generic.List[System.Diagnostics.Process]]::new()
function Start-Child([string[]]$Arguments) {
    $info = [System.Diagnostics.ProcessStartInfo]::new($exe)
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    foreach ($arg in $Arguments) { $info.ArgumentList.Add($arg) }
    $proc = [System.Diagnostics.Process]::Start($info)
    if ($null -eq $proc) { throw 'Could not start owned child.' }
    $owned.Add($proc)
    return $proc
}
function Read-Receipt($proc, [int]$TimeoutMs = 3000) {
    $line = $proc.StandardOutput.ReadLineAsync()
    if (-not $line.Wait($TimeoutMs)) { throw 'Owned child receipt timeout.' }
    if ($null -eq $line.Result) { throw 'Owned child closed stdout before receipt.' }
    return ($line.Result | ConvertFrom-Json)
}
function Wait-Exit($proc, [int]$Expected, [int]$TimeoutMs = 3000) {
    if (-not $proc.WaitForExit($TimeoutMs)) { throw 'Owned child exit deadline exceeded.' }
    if ($proc.ExitCode -ne $Expected) {
        throw "Unexpected owned child exit code $($proc.ExitCode); expected $Expected."
    }
}
function Start-Check([string]$Id, [int]$HoldMs, [string]$Frame) {
    $proc = Start-Child @('supervised-preview-check', '--await-supervisor', '--lease-id', $Id, '--hold-ms', "$HoldMs")
    $proc.StandardInput.Write($Frame)
    $proc.StandardInput.Close()
    return $proc
}
function Frame([string]$Id) { return "AllAloud-supervised-preview-check-v1 $Id" + [char]10 }
function Stop-Check([string]$Id) {
    $proc = Start-Child @('stop-preview', '--lease-id', $Id)
    $proc.StandardInput.Close()
    return $proc
}
function Require-Receipt($receipt, [string]$Status, [string]$Reason = '') {
    if ($receipt.event -ne 'supervised-preview' -or $receipt.status -ne $Status) {
        throw "Unexpected preflight status: $($receipt.status), reason: $($receipt.reason)"
    }
    if ($Reason -ne '' -and $receipt.reason -ne $Reason) {
        throw "Unexpected preflight reason: $($receipt.reason)"
    }
}

$flagBefore = Get-ReaderFlag
try {
    $badId = [guid]::NewGuid().ToString('N')
    $bad = Start-Check $badId 100 (Frame ([guid]::NewGuid().ToString('N')))
    Require-Receipt (Read-Receipt $bad) 'refused' 'supervisor-frame'
    Wait-Exit $bad 1

    $id = [guid]::NewGuid().ToString('N')
    $first = Start-Check $id 10000 (Frame $id)
    $ready = Read-Receipt $first
    if ($ready.status -eq 'refused') {
        Wait-Exit $first 1
        throw "Native preflight not admitted: $($ready.reason). Use an ordinary medium-integrity interactive Default desktop with no running AllAloud. No reader was activated."
    }
    Require-Receipt $ready 'ready'
    if ($ready.profile -ne 'memory-only' -or $ready.hooks -ne $false -or
        $ready.speech -ne $false -or $ready.global_flag_touched -ne $false) {
        throw 'Unexpected readiness contract.'
    }

    $duplicateId = [guid]::NewGuid().ToString('N')
    $duplicate = Start-Check $duplicateId 100 (Frame $duplicateId)
    Require-Receipt (Read-Receipt $duplicate) 'refused' 'desktop-owned'
    Wait-Exit $duplicate 1

    $wrong = Stop-Check ([guid]::NewGuid().ToString('N'))
    Require-Receipt (Read-Receipt $wrong) 'refused' 'no-preview-endpoint'
    Wait-Exit $wrong 1
    if ($first.HasExited) { throw 'Owned lease expired before targeted stop.' }

    # Only the freshly generated ID of this supervisor's owned child is used.
    $stop = Stop-Check $id
    Require-Receipt (Read-Receipt $stop) 'stop-requested'
    Wait-Exit $stop 0
    Require-Receipt (Read-Receipt $first) 'retired' 'stop-request'
    Wait-Exit $first 0

    $deadlineId = [guid]::NewGuid().ToString('N')
    $deadline = Start-Check $deadlineId 250 (Frame $deadlineId)
    Require-Receipt (Read-Receipt $deadline) 'ready'
    Require-Receipt (Read-Receipt $deadline) 'retired' 'hold-deadline'
    Wait-Exit $deadline 0

    $flagAfter = Get-ReaderFlag
    if ($flagBefore -ne $flagAfter) { throw 'Observed screen-reader flag changed during preflight.' }
    [ordered]@{
        status = 'passed'
        executable_sha256 = $actual.ToLowerInvariant()
        wrong_frame = 'refused'
        duplicate = 'refused'
        wrong_lease = 'refused'
        targeted_stop = 'retired'
        deadline = 'retired'
        global_flag_equal_before_after = $true
        reader_activated = $false
    } | ConvertTo-Json -Compress
} finally {
    # Cleanup is restricted to subprocess objects owned by this verifier.
    foreach ($proc in $owned) {
        if (-not $proc.HasExited) {
            $proc.Kill()
            [void]$proc.WaitForExit(3000)
        }
        $proc.Dispose()
    }
}
