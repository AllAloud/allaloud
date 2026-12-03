# Native installed-voice qualification. No installation, network access or
# changes to security settings are performed by this script.
param(
    [Parameter(Mandatory=$true)][string]$VoiceId,
    [string]$Lab = 'target/release/okur-lab.exe',
    [string]$OutputDirectory = 'diagnostics/voice-render'
)
$ErrorActionPreference = 'Stop'
$diag = (New-Item -ItemType Directory -Force $OutputDirectory).FullName
$labPath = (Resolve-Path $Lab).Path
function Invoke-VoiceRender([string]$Id, [string]$Path, [bool]$ShouldPass) {
    $info = [Diagnostics.ProcessStartInfo]::new()
    $info.FileName = $labPath
    $info.UseShellExecute = $false
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    foreach ($arg in @('render-voice','--voice',$Id,'--text','AllAloud synthetic natural speech qualification.','--output',$Path)) {
        $info.ArgumentList.Add($arg)
    }
    $process = [Diagnostics.Process]::Start($info)
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        if (!$process.WaitForExit(45000)) {
            $process.Kill($true)
            throw 'Voice provider exceeded the 45-second diagnostic process deadline'
        }
        $out = $stdout.GetAwaiter().GetResult()
        $err = $stderr.GetAwaiter().GetResult()
        if ($ShouldPass) {
            if ($process.ExitCode -ne 0) { throw "Selected voice render failed: $err" }
            $result = ($out.Trim().Split([Environment]::NewLine, [StringSplitOptions]::RemoveEmptyEntries) | Select-Object -Last 1) | ConvertFrom-Json
            if ($result.voice_id -cne $Id -or $result.pcm_bytes -le 0) {
                throw 'Render did not report the requested identity and PCM data'
            }
            $result
        } elseif ($process.ExitCode -eq 0 -or (Test-Path $Path) -or $err -notmatch 'voice missing or ambiguous') {
            throw "Unknown voice was not explicitly rejected: $out $err"
        }
    } finally { $process.Dispose() }
}
$sample = Join-Path $diag 'selected-voice.wav'
$unknown = Join-Path $diag 'unknown-voice.wav'
if ((Test-Path $sample) -or (Test-Path $unknown)) { throw 'Use a fresh output directory; refusing to overwrite samples' }
$result = Invoke-VoiceRender $VoiceId $sample $true
Invoke-VoiceRender ('AllAloud-invalid-' + [guid]::NewGuid()) $unknown $false
@{
    schema = 1; architecture = [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture.ToString()
    selected = $result; unknown_voice_rejected = $true
    sample_sha256 = (Get-FileHash -Algorithm SHA256 $sample).Hash
    offline_verified = $false
    limitation = 'Selected installed voice rendered non-silent PCM; offline status and listening quality require independent verification.'
} | ConvertTo-Json -Depth 6 | Set-Content -Encoding utf8 (Join-Path $diag 'voice-render-result.json')
