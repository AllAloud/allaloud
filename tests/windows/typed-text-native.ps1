# Real registered C0/C1 actions on the private synthetic browser only.
# CDP observes independent DOM state and exercises real browser composition;
# it is not a physical operating-system IME qualification.
$ErrorActionPreference='Stop'
$root=(Get-Location).Path
$diag=(New-Item -ItemType Directory -Force 'diagnostics/TypedTextNative').FullName
. (Join-Path $PSScriptRoot 'runner-preflight.ps1')
. (Join-Path $PSScriptRoot 'native-environment.ps1')
$lab=Join-Path $root 'target/release/okur-lab.exe'
$work=Join-Path $env:RUNNER_TEMP ('allaloud-typed-text-'+[guid]::NewGuid())
[void](New-Item -ItemType Directory -Force $work)
$html=Join-Path $work 'typed-text.html'
$profile=Join-Path $work 'private-profile'
$browserProcess=$null
$socket=$null
$results=[Collections.Generic.List[object]]::new()
$script:request=0
function Record-Case($Name,$Status,$Detail,$Before=$null,$After=$null) {
    $results.Add(@{name=$Name;status=$Status;detail=$Detail;before=$Before;after=$After})
    Write-Host "[$Status] $Name - $Detail"
}
function Cdp([string]$Method,[hashtable]$Parameters) {
    $script:request++
    $id=$script:request
    $json=@{id=$id;method=$Method;params=$Parameters}|ConvertTo-Json -Compress -Depth 8
    $bytes=[Text.Encoding]::UTF8.GetBytes($json)
    $timeout=[Threading.CancellationTokenSource]::new(5000)
    try {
        [void]$socket.SendAsync([ArraySegment[byte]]::new($bytes),[Net.WebSockets.WebSocketMessageType]::Text,$true,$timeout.Token).GetAwaiter().GetResult()
        for($i=0;$i -lt 32;$i++) {
            $stream=[IO.MemoryStream]::new()
            try {
                $buffer=[byte[]]::new(4096)
                do {
                    $part=$socket.ReceiveAsync([ArraySegment[byte]]::new($buffer),$timeout.Token).GetAwaiter().GetResult()
                    if($part.MessageType -ne [Net.WebSockets.WebSocketMessageType]::Text){throw 'Unexpected private CDP message'}
                    $stream.Write($buffer,0,$part.Count)
                    if($stream.Length -gt 65536){throw 'Private CDP message exceeds bound'}
                } until($part.EndOfMessage)
                $reply=[Text.Encoding]::UTF8.GetString($stream.ToArray())|ConvertFrom-Json
            } finally {$stream.Dispose()}
            if($reply.id -eq $id) {
                if($reply.error){throw "Private CDP method failed: $Method"}
                return $reply.result
            }
        }
        throw 'Private CDP response unavailable'
    } finally {$timeout.Dispose()}
}
function Eval([string]$Expression) {
    $reply=Cdp 'Runtime.evaluate' @{expression=$Expression;returnByValue=$true}
    if($reply.exceptionDetails){throw 'Synthetic DOM oracle evaluation failed'}
    return $reply.result.value
}
function Assert-Front {
    $actual=Get-LabForeground
    if($actual.pid -ne $browserProcess.Id -or $actual.title -notlike 'AllAloud C0 Text Fixture*'){
        throw 'Original private browser process/foreground not current'
    }
}
function Read-Dom {
    Assert-Front
    $state=Eval 'window.fixtureState()'
    if(!$state.focus){throw 'Independent DOM focus is not the original input'}
    return $state
}
function Run-Lab([string]$Case) {
    Assert-Front
    $info=[Diagnostics.ProcessStartInfo]::new()
    $info.FileName=$lab
    $info.UseShellExecute=$false
    $info.CreateNoWindow=$true
    $info.RedirectStandardOutput=$true
    $info.RedirectStandardError=$true
    $info.Environment['ALLALOUD_CI_TYPED_TEXT_FIXTURE']='1'
    foreach($arg in @('typed-text-fixture','--pid',[string]$browserProcess.Id,'--case',$Case)){
        $info.ArgumentList.Add($arg)
    }
    $process=[Diagnostics.Process]::Start($info)
    try {
        $stdout=$process.StandardOutput.ReadToEndAsync()
        $stderr=$process.StandardError.ReadToEndAsync()
        if(!$process.WaitForExit(22000)) {
            $process.Kill($true)
            [void]$process.WaitForExit(3000)
            throw 'Native fixture host did not drain within bound'
        }
        [IO.File]::WriteAllText((Join-Path $diag "$Case.stdout.txt"),$stdout.GetAwaiter().GetResult())
        [IO.File]::WriteAllText((Join-Path $diag "$Case.stderr.txt"),$stderr.GetAwaiter().GetResult())
        if($process.ExitCode -ne 0){throw "Native host receipt failed for $Case (see exact stderr)"}
    } finally {$process.Dispose()}
}
try {
    @'
<!doctype html><meta charset="utf-8"><title>AllAloud C0 Text Fixture</title>
<label>AllAloud C0 synthetic text<input id="edit" type="text" autocomplete="off"></label>
<script>
const edit=document.getElementById("edit");
let composing=false, starts=0, ends=0;
edit.addEventListener("compositionstart",()=>{composing=true;starts++});
edit.addEventListener("compositionend",()=>{composing=false;ends++});
window.fixtureState=()=>({value:edit.value,start:edit.selectionStart,end:edit.selectionEnd,
direction:edit.selectionDirection,focus:document.activeElement===edit,composing,starts,ends});
window.resetFixture=()=>{edit.focus();edit.value="A😀B";edit.setSelectionRange(0,0);return fixtureState()};
resetFixture();
</script>
'@ | Set-Content -Encoding utf8 $html
    $chrome=@($env:ProgramFiles,[Environment]::GetEnvironmentVariable('ProgramFiles(x86)')) | Where-Object {$_} | ForEach-Object {Join-Path $_ 'Google/Chrome/Application/chrome.exe'} | Where-Object {Test-Path $_} | Select-Object -First 1
    if(!$chrome){throw 'Native Chrome provider unavailable'}
    $uri=([uri]$html).AbsoluteUri
    $browserProcess=Start-Process $chrome -ArgumentList @('--no-first-run','--no-default-browser-check','--disable-background-networking','--force-renderer-accessibility','--enable-features=UiaProvider','--remote-debugging-address=127.0.0.1','--remote-debugging-port=0',('--user-data-dir="'+$profile+'"'),('"'+$uri+'"')) -PassThru
    [void](Write-LabProcessArchitecture 'typed-text-private-browser' $browserProcess.Id (Join-Path $diag 'process-architecture.jsonl'))
    $portFile=Join-Path $profile 'DevToolsActivePort'
    $deadline=[Diagnostics.Stopwatch]::StartNew()
    do {
        if(Test-Path $portFile){break}
        if($deadline.Elapsed.TotalSeconds -ge 25){throw 'Private browser debugging endpoint unavailable'}
        Start-Sleep -Milliseconds 100
    } while($true)
    $port=[int](Get-Content $portFile|Select-Object -First 1)
    if($port -le 0 -or $port -gt 65535){throw 'Invalid private browser port'}
    $deadline.Restart()
    do {
        $targets=Invoke-RestMethod -Uri "http://127.0.0.1:$port/json/list" -TimeoutSec 3
        $pages=@(foreach($target in $targets){
            if($target.type -is [string] -and $target.type -ceq 'page' -and $target.url -is [string] -and $target.url -ceq $uri){$target}
        })
        if($pages.Count -eq 1){break}
        if($deadline.Elapsed.TotalSeconds -ge 20){throw 'Exact private fixture target unavailable'}
        Start-Sleep -Milliseconds 100
    } while($true)
    $socketUrl=$pages[0].webSocketDebuggerUrl
    if($socketUrl -isnot [string] -or !$socketUrl){throw 'Expected exactly one scalar fixture WebSocket URL'}
    $endpoint=[uri]$socketUrl
    if($endpoint.Host -ne '127.0.0.1' -or $endpoint.Port -ne $port){throw 'Nonloopback private CDP endpoint refused'}
    $socket=[Net.WebSockets.ClientWebSocket]::new()
    $timeout=[Threading.CancellationTokenSource]::new(5000)
    try {[void]$socket.ConnectAsync($endpoint,$timeout.Token).GetAwaiter().GetResult()} finally {$timeout.Dispose()}
    $deadline.Restart()
    do {
        try {Assert-Front;break} catch {
            if($deadline.Elapsed.TotalSeconds -ge 15){throw}
            [void](Invoke-LabDesktopPreflight (Join-Path $diag 'foreground.jsonl'))
            & $lab front 'AllAloud C0 Text Fixture' | Out-Null
            Start-Sleep -Milliseconds 200
        }
    } while($true)
    Record-Case 'typed-native-ready' 'passed' 'Exact private Chrome PID and independent DOM'
    foreach($case in @('select','replace','unknown','active')){
        $before=$null;$after=$null
        try {
            $existing=Read-Dom
            if($existing.composing){
                [void](Cdp 'Input.imeSetComposition' @{text='';selectionStart=0;selectionEnd=0})
                $ended=Read-Dom
                if($ended.composing){throw 'Independent browser composition did not end'}
            }
            [void](Eval 'window.resetFixture()')
            $before=Read-Dom
            if($before.value -cne 'A😀B' -or $before.start -ne 0 -or $before.end -ne 0 -or $before.composing){throw 'Exact synthetic initial DOM state mismatch'}
            if($case -in @('active','unknown')){
                [void](Cdp 'Input.imeSetComposition' @{text='あ';selectionStart=1;selectionEnd=1;replacementStart=0;replacementEnd=0})
                $before=Read-Dom
                if(!$before.composing -or $before.starts -lt 1){throw 'Browser did not enter actual composition'}
            }
            Run-Lab $case
            $after=Read-Dom
            switch($case){
                'select' {if($after.value -cne 'A😀B' -or $after.start -ne 1 -or $after.end -ne 3){throw 'Independent DOM selection mismatch'}}
                'replace' {if($after.value -cne 'Cé' -or $after.start -ne 2 -or $after.end -ne 2){throw 'Independent DOM replacement/caret mismatch'}}
                {$_ -in @('active','unknown')} {
                    if(!$after.composing -or $after.value -cne $before.value -or $after.start -ne $before.start -or $after.end -ne $before.end -or $after.starts -ne $before.starts -or $after.ends -ne $before.ends){throw 'Active composition was mutated by reader request'}
                }
            }
            Record-Case "typed-native-$case" 'passed' 'Actual registered native owner receipt/refusal and independent DOM state matched' $before $after
        } catch {
            try {$after=Read-Dom} catch {}
            Record-Case "typed-native-$case" 'failed' $_.Exception.Message $before $after
        }
    }
} catch {
    Record-Case 'typed-native-ready' 'failed' $_.Exception.Message
} finally {
    if($socket){$socket.Dispose()}
    if($browserProcess -and !$browserProcess.HasExited){Stop-Process -Id $browserProcess.Id -Force -ErrorAction SilentlyContinue}
    foreach($id in @('typed-native-ready','typed-native-select','typed-native-replace','typed-native-active','typed-native-unknown')){
        if(!@($results|Where-Object name -eq $id).Count){Record-Case $id 'not-reached' 'Prior fixture setup failed'}
    }
    ConvertTo-Json -InputObject $results.ToArray() -Depth 6|Set-Content -Encoding utf8 (Join-Path $diag 'live-results.json')
}
if(@($results|Where-Object status -eq 'failed').Count -or @($results|Where-Object status -eq 'passed').Count -ne 5){throw 'Typed native receipt qualification failed'}
