$ErrorActionPreference = 'Stop'
$diag = (New-Item -ItemType Directory -Force diagnostics).FullName
& target/release/okur.exe voices --engine onecore | Tee-Object (Join-Path $diag 'onecore-voices.txt')
if ($LASTEXITCODE -ne 0) { throw 'Screen reader OneCore voice query failed' }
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
# Exercise the exact selected voice through AllAloud's own SAPI driver,
# independent of the runner's ability to play to an audio endpoint.
$stockVoice = $voice.GetVoices().Item(0).Id
& (Join-Path $PSScriptRoot 'voice-render-smoke.ps1') -VoiceId $stockVoice -Lab $lab -OutputDirectory (Join-Path $diag 'voice-render')
$results.Add(@{name='selected-sapi-voice-render';status='passed';detail='Exact installed token rendered non-silent PCM through AllAloud; unknown token rejected'})

try {
    function Render-Queue([string]$Name,[bool]$Purge) {
        $file = Join-Path $diag "$Name.wav"
        $v = New-Object -ComObject SAPI.SpVoice
        $out = New-Object -ComObject SAPI.SpFileStream
        $paused = $false
        try {
            $out.Open($file,3,$false)
            $v.AudioOutputStream = $out
            if ($Purge) {
                $v.Pause()
                $paused = $true
                [void]$v.Speak(('Long synthetic queued sentence. ' * 100),1)
                # SPF_ASYNC | SPF_PURGEBEFORESPEAK, while playback is still paused.
                [void]$v.Speak('Replacement utterance.',3)
                $v.Resume()
                $paused = $false
                if (!$v.WaitUntilDone(15000)) { throw 'Replacement synthesis did not complete' }
            } else { [void]$v.Speak('Replacement utterance.') }
        } finally {
            if ($paused) { $v.Resume() }
            $out.Close()
        }
        (Get-Item $file).Length
    }
    $short = Render-Queue 'sapi-short-reference' $false
    $purged = Render-Queue 'sapi-queue-purge' $true
    if ($short -le 44 -or $purged -le 44 -or [math]::Abs($short-$purged) -gt [math]::Max(4096,$short*0.1)) {
        throw "SAPI queued purge output differs from replacement-only reference: $short vs $purged"
    }
    $results.Add(@{name='sapi-queued-purge';status='passed';reference_bytes=$short;purged_bytes=$purged;detail='Paused queued speech replaced before rendering; not active audible interruption'})
} catch {
    $results.Add(@{name='sapi-queued-purge';status='failed';detail=$_.Exception.Message})
    ConvertTo-Json -InputObject @($results.ToArray()) -Depth 5 | Set-Content -Encoding utf8 (Join-Path $diag 'speech-results.json')
    throw
}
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
    if (@($results | Where-Object { $_.name -eq 'default-audio-endpoint' -and $_.status -eq 'blocked' }).Count) {
        $results.Add(@{name='active-audible-interruption';status='blocked';detail='No attributable audio endpoint activity; physical onset not measured'})
    } else {
        $results.Add(@{name='active-audible-interruption';status='not-tested';detail='System mix peak alone cannot identify replacement utterance'})
    }
    ConvertTo-Json -InputObject @($results.ToArray()) -Depth 5 | Set-Content -Encoding utf8 (Join-Path $diag 'speech-results.json')
}

# A recognized missing endpoint is an explicitly reported capability block, not
# a failed mandatory SAPI-file-render gate. PowerShell otherwise returns the
# native probe's stale exit status to Actions.
exit 0
