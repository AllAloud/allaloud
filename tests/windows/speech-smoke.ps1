$ErrorActionPreference = 'Stop'
$diag = (New-Item -ItemType Directory -Force diagnostics).FullName
& target/release/AllAloud.exe voices --engine sapi5 | Tee-Object (Join-Path $diag 'sapi-voices.txt')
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
