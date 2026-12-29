<#
.SYNOPSIS
  Safe portable launcher for AllAloud Private Beta Control Center on Windows.
  Starts strictly OFF by default; never installs startup entries, modifies the
  SPI screen-reader flag, or opens an unmarked legacy profile.
#>
param(
    [string]$IsolatedProfileDir = ""
)
$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$okur = Join-Path $here 'okur.exe'
$okurUi = Join-Path $here 'okur-ui.exe'
if (-not (Test-Path -LiteralPath $okur) -or -not (Test-Path -LiteralPath $okurUi)) {
    throw 'AllAloud Private Beta requires both okur.exe and okur-ui.exe in the extracted folder.'
}

$argsList = @('control-center')
if ($IsolatedProfileDir -ne '') {
    $marker = Join-Path $IsolatedProfileDir '.allaloud-isolated-preview'
    if (Test-Path -LiteralPath $marker) {
        $argsList += @('--isolated-profile-reopen', $IsolatedProfileDir)
    } elseif (-not (Test-Path -LiteralPath $IsolatedProfileDir)) {
        $argsList += @('--isolated-profile-new', $IsolatedProfileDir)
    } else {
        throw "Refused unmarked existing directory '$IsolatedProfileDir'. Pass a new folder or a marked AllAloud isolated folder."
    }
}

& $okur @argsList
exit $LASTEXITCODE
