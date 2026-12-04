$ErrorActionPreference = 'Stop'
$diag = (New-Item -ItemType Directory -Force diagnostics).FullName
$lab = 'target/release/okur-lab.exe'
$results = [Collections.Generic.List[object]]::new()
# All voice enumeration, file rendering, queue and endpoint probes are independent.
# Never let an early backend failure erase the rest of the evidence.
foreach ($engine in @('onecore','sapi5')) {
    $name=if ($engine -eq 'onecore') {'onecore-voice-query'} else {'sapi-voice-query'}
    try {
        $out=Join-Path $diag "$engine-voices.txt"
        $err=Join-Path $diag "$engine-voices-stderr.txt"
        $probe=Start-Process 'target/release/okur.exe' -ArgumentList @('voices','--engine',$engine) -NoNewWindow -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
        if (!$probe.WaitForExit(20000)) {
            Stop-Process -Id $probe.Id -Force -ErrorAction SilentlyContinue
            throw "$engine voice query exceeded 20 second diagnostic deadline"
        }
        if ($probe.ExitCode -ne 0) {throw "$engine voice query exited $($probe.ExitCode); see voice diagnostic stderr"}
        if (!(Test-Path $out) -or !(Get-Content -Raw $out)) {throw "$engine voice query returned no inventory"}
        $results.Add(@{name=$name;status='passed';detail='Explicit backend voice inventory returned; not synthesis or acoustic proof'})
    } catch {
        $results.Add(@{name=$name;status='failed';detail=$_.Exception.Message})
    }
}
$stockVoice=$null
try {
    $voice=New-Object -ComObject SAPI.SpVoice
    if ($voice.GetVoices().Count -lt 1) {throw 'No SAPI voices installed'}
    $stockVoice=$voice.GetVoices().Item(0).Id
    $stream=New-Object -ComObject SAPI.SpFileStream
    $wav=Join-Path $diag 'sapi-synthetic.wav'
    try {
        $stream.Open($wav,3,$false)
        $voice.AudioOutputStream=$stream
        [void]$voice.Speak('AllAloud synthetic speech test.')
    } finally {$stream.Close()}
    if ((Get-Item $wav).Length -le 44) {throw 'SAPI produced no audio samples'}
    $results.Add(@{name='sapi-file-render';status='passed';bytes=(Get-Item $wav).Length;detail='COM SAPI file render, not acoustic'})
} catch {
    $results.Add(@{name='sapi-file-render';status='failed';detail=$_.Exception.Message})
}
if ($stockVoice) {
    try {
        & (Join-Path $PSScriptRoot 'voice-render-smoke.ps1') -VoiceId $stockVoice -Lab $lab -OutputDirectory (Join-Path $diag 'voice-render')
        $results.Add(@{name='selected-sapi-voice-render';status='passed';detail='Exact installed token rendered non-silent PCM through AllAloud; unknown token rejected'})
    } catch {
        $results.Add(@{name='selected-sapi-voice-render';status='failed';detail=$_.Exception.Message})
    }
} else {
    $results.Add(@{name='selected-sapi-voice-render';status='not-reached';detail='No exact installed SAPI voice token acquired'})
}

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
if (@($results | Where-Object { $_.status -in @('failed','not-reached') }).Count) {throw 'One or more required independent speech probes failed; see speech-results.json'}
exit 0
