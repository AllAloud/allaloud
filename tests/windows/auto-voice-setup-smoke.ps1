# This test performs a real machine-wide third-party COM registration.
# Run only on disposable native hosted Windows test machines.
$ErrorActionPreference = 'Stop'
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$principal = [Security.Principal.WindowsPrincipal]::new($identity)
if (!$principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Automatic provisioning test requires an already elevated disposable runner'
}
$engine = 'HKLM:\Software\Classes\CLSID\{013ab33b-ad1a-401c-8bee-f6e2b046a94e}\InprocServer32'
$enumerator = 'HKLM:\Software\Classes\CLSID\{b8b9e38f-e5a2-4661-9fde-4ac7377aa6f6}\InprocServer32'
$config = 'HKCU:\Software\NaturalVoiceSAPIAdapter\Enumerator'
if ((Test-Path $engine) -or (Test-Path $enumerator) -or (Test-Path $config)) { throw 'Runner already has adapter state' }
$diag = (New-Item -ItemType Directory -Force diagnostics).FullName
$exe = (Resolve-Path 'target/release/okur.exe').Path
# The actual automatic adapter provisioning code, not a mocked setup.
& $exe setup-natural-voices --adapter-only
if ($LASTEXITCODE -ne 0) { throw 'First-run provisioning failed' }
$registered = (Get-Item $engine).GetValue('')
$registeredEnum = (Get-Item $enumerator).GetValue('')
if ($registered -ine $registeredEnum -or !$registered.StartsWith((Join-Path $env:ProgramFiles 'AllAloud-NaturalVoiceSAPIAdapter-0.2.11-'),[StringComparison]::OrdinalIgnoreCase)) { throw 'Incorrect protected installation path' }
$settings = Get-ItemProperty $config
if ($settings.NoNarratorVoices -ne 0 -or $settings.NoEdgeVoices -ne 1 -or $settings.NoAzureVoices -ne 1) { throw 'Offline-only preferences not applied' }
# Retry preserves registered path and avoids reinstalling.
& $exe setup-natural-voices --adapter-only
if ($LASTEXITCODE -ne 0 -or (Get-Item $engine).GetValue('') -ine $registered) { throw 'Retry was not idempotent' }
& $exe voices --engine sapi5
if ($LASTEXITCODE -ne 0) { throw 'Installed provider prevents SAPI enumeration' }
@{status='passed';registered_path=$registered;idempotent=$true;offline_sources_configured=$true;natural_voice_model_installed=$false} | ConvertTo-Json | Set-Content -Encoding utf8 (Join-Path $diag 'auto-voice-setup.json')
