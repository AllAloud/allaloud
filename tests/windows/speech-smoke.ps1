$ErrorActionPreference = 'Stop'
$diag = (New-Item -ItemType Directory -Force diagnostics).FullName
& target/release/okur.exe voices --engine sapi5 | Tee-Object (Join-Path $diag 'sapi-voices.txt')
if ($LASTEXITCODE -ne 0) { throw 'Screen reader SAPI voice query failed' }
$voice = New-Object -ComObject SAPI.SpVoice
if ($voice.GetVoices().Count -lt 1) { throw 'No SAPI voices installed' }
$stream = New-Object -ComObject SAPI.SpFileStream
$wav = Join-Path $diag 'sapi-synthetic.wav'
try {
    $stream.Open($wav, 3, $false)
    $voice.AudioOutputStream = $stream
    [void]$voice.Speak('AllAloud synthetic speech test.')
} finally { $stream.Close() }
if ((Get-Item $wav).Length -le 44) { throw 'SAPI produced no audio samples' }
Write-Host "SAPI produced $((Get-Item $wav).Length) bytes of synthetic WAV audio."

$lab = 'target/release/okur-lab.exe'
$results = [Collections.Generic.List[object]]::new()
$results.Add(@{name='sapi-file-render';status='passed';bytes=(Get-Item $wav).Length})
try {
    $probe = & $lab wait-silence --onset-ms 600 --quiet-ms 200 --max-ms 1500 2>&1
    $code = $LASTEXITCODE
    $probe | Out-File (Join-Path $diag 'audio-endpoint-probe.txt')
    if ($code -ne 0) {
        if (($probe -join ' ') -match 'Failed to get default audio endpoint') {
            $results.Add(@{name='default-audio-endpoint';status='blocked';detail='No default render endpoint available on runner'})
        } else { throw "Audio endpoint probe failed: $probe" }
    } else {
        $quiet = ($probe | Select-Object -Last 1) | ConvertFrom-Json
        if (!$quiet.settled -or $quiet.heard_audio) {
            $results.Add(@{name='default-audio-endpoint';status='blocked';detail='System mix was not quiet; cannot attribute peak to synthetic speech'})
        } else {
            $samples = @()
            for ($i=0; $i -lt 5; $i++) {
                $out = & $lab speak 'AllAloud endpoint test.' --engine sapi5 --measure-latency 2>&1
                $code = $LASTEXITCODE
                $out | Out-File (Join-Path $diag 'audio-endpoint-samples.txt') -Append
                if ($code -ne 0 -or ($out -join ' ') -notmatch 'latency_ms=(\d+)') {
                    throw "SAPI endpoint activity was not measured: $out"
                }
                $samples += [int]$Matches[1]
            }
            $results.Add(@{name='default-audio-endpoint';status='passed';samples_ms=$samples;detail='Synthesizer call to system render endpoint peak; not human-audible or process-isolated'})
        }
    }
} catch {
    $results.Add(@{name='default-audio-endpoint';status='failed';detail=$_.Exception.Message})
    throw
} finally {
    ConvertTo-Json -InputObject @($results.ToArray()) -Depth 5 | Set-Content -Encoding utf8 (Join-Path $diag 'speech-results.json')
}
