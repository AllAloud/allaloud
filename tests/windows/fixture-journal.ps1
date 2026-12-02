# Synthetic fixture only; this is an independent record of delivered UI actions.
function Write-FixtureEvent([string]$Kind,[string]$Control,[string]$Value='') {
    if (!$Journal) { return }
    $event = @{
        schema=1; kind=$Kind; control=$Control; value=$Value; pid=$PID
        t_ms=[DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
        qpc_ticks=[Diagnostics.Stopwatch]::GetTimestamp()
        qpc_frequency=[Diagnostics.Stopwatch]::Frequency
    }
    [IO.File]::AppendAllText($Journal, (($event | ConvertTo-Json -Compress) + [Environment]::NewLine))
}
