# Embedded setup; no security or execution-policy changes.
$ErrorActionPreference = 'Stop'
$classes = @('{013ab33b-ad1a-401c-8bee-f6e2b046a94e}','{b8b9e38f-e5a2-4661-9fde-4ac7377aa6f6}')
foreach ($hive in @('HKLM','HKCU')) {
    foreach ($clsid in $classes) {
        if (Test-Path "${hive}:\Software\Classes\CLSID\$clsid\InprocServer32") {
            Write-Host 'Existing adapter preserved.'
            exit 0
        }
    }
}
if (Test-Path 'HKLM:\SOFTWARE\Microsoft\Speech\Voices\TokenEnums\NaturalVoiceEnumerator') { exit 1 }
if ([int](Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion').CurrentBuildNumber -lt 22621) { exit 1 }
$config = 'HKCU:\Software\NaturalVoiceSAPIAdapter\Enumerator'
if (Test-Path $config) {
    $current = Get-ItemProperty $config
    if ($current.NoEdgeVoices -ne 1 -or $current.NoAzureVoices -ne 1 -or $current.NoNarratorVoices -eq 1) {
        Write-Host 'Existing adapter settings preserved; offline setup skipped.'
        exit 1
    }
} else {
    New-Item -Path $config -Force | Out-Null
    New-ItemProperty -Path $config -Name NoEdgeVoices -PropertyType DWord -Value 1 | Out-Null
    New-ItemProperty -Path $config -Name NoAzureVoices -PropertyType DWord -Value 1 | Out-Null
    New-ItemProperty -Path $config -Name NoNarratorVoices -PropertyType DWord -Value 0 | Out-Null
}
if ($architecture -notin @('ARM64','x64')) { exit 1 }
# Fixed embedded elevated command; encoding is only for argument quoting.
$installer = @'
$ErrorActionPreference = 'Stop'
$classes = @('{013ab33b-ad1a-401c-8bee-f6e2b046a94e}','{b8b9e38f-e5a2-4661-9fde-4ac7377aa6f6}')
foreach ($clsid in $classes) {
    if (Test-Path "HKLM:\Software\Classes\CLSID\$clsid\InprocServer32") { exit 1 }
}
if (Test-Path 'HKLM:\SOFTWARE\Microsoft\Speech\Voices\TokenEnums\NaturalVoiceEnumerator') { exit 1 }
if ($architecture -eq 'ARM64') {
    $asset = 'NaturalVoiceSAPIAdapter_v0.2.11_ARM64.zip'
    $sha = '4c924250cbacacb0581cc842ca533c9063666418b2d90fa1f5edaf0113519268'
    $expected = 0xaa64
} elseif ($architecture -eq 'x64') {
    $asset = 'NaturalVoiceSAPIAdapter_v0.2.11_x86_x64.zip'
    $sha = '01a0d38e4b42750af3cbd82a120215c83bea9a5b1ae133805e0f82819c911994'
    $expected = 0x8664
} else { exit 1 }
# New protected directory; never execute or register from a shared folder.
$root = Join-Path ([Environment]::GetFolderPath('ProgramFiles')) ('AllAloud-NaturalVoiceSAPIAdapter-0.2.11-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root | Out-Null
$archive = Join-Path $root 'upstream.zip'
try {
    Write-Host 'Downloading pinned NaturalVoiceSAPIAdapter release...'
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    Invoke-WebRequest -UseBasicParsing -Uri ('https://github.com/gexgd0419/NaturalVoiceSAPIAdapter/releases/download/v0.2.11/' + $asset) -OutFile $archive -TimeoutSec 90
    if ((Get-FileHash $archive -Algorithm SHA256).Hash -ine $sha) { throw 'Adapter ZIP checksum mismatch' }
    $payload = Join-Path $root 'payload'
    Expand-Archive -LiteralPath $archive -DestinationPath $payload
    $dll = Join-Path (Join-Path $payload $architecture) 'NaturalVoiceSAPIAdapter.dll'
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($dll))
    try {
        if ($reader.ReadUInt16() -ne 0x5a4d) { throw 'Invalid DOS header' }
        $reader.BaseStream.Position = 0x3c
        $reader.BaseStream.Position = $reader.ReadInt32()
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne $expected) { throw 'Wrong adapter architecture' }
    } finally { $reader.Dispose() }
    foreach ($clsid in $classes) {
        if (Test-Path "HKLM:\Software\Classes\CLSID\$clsid\InprocServer32") { throw 'Registration changed during setup' }
    }
    $regsvr = Join-Path $env:SystemRoot 'System32\regsvr32.exe'
    $process = Start-Process -FilePath $regsvr -ArgumentList ('/s "' + $dll + '"') -PassThru
    if (!$process.WaitForExit(30000)) { $process.Kill(); throw 'Registration timed out' }
    if ($process.ExitCode -ne 0) { throw ('Registration failed: ' + $process.ExitCode) }
    $registered = (Get-Item "HKLM:\Software\Classes\CLSID\$($classes[0])\InprocServer32").GetValue('')
    $forwarder = Join-Path (Split-Path $dll) 'Arm64XForwarder.dll'
    if ($registered -ine $dll -and !($architecture -eq 'ARM64' -and $registered -ieq $forwarder)) { throw 'Unexpected registered path' }
    $registeredEnumerator = (Get-Item "HKLM:\Software\Classes\CLSID\$($classes[1])\InprocServer32").GetValue('')
    if ($registeredEnumerator -ine $registered) { throw 'Enumerator registration mismatch' }
    $tokenEnum = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Speech\Voices\TokenEnums\NaturalVoiceEnumerator'
    if ($tokenEnum.CLSID -ine $classes[1]) { throw 'SAPI token enumerator missing' }
    Remove-Item -LiteralPath $archive -Force
    Write-Host 'Natural voice adapter installed.'
    exit 0
} catch {
    # Preserve payload if registration might have partially succeeded.
    Write-Warning $_.Exception.Message
    exit 1
}
'@
$command = '$architecture = ' + "'" + $architecture + "'" + [Environment]::NewLine + $installer
$encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($command))
$nativePs = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
Write-Host 'Installing the pinned natural voice adapter. Windows may ask for administrator approval.'
try {
    $process = Start-Process -FilePath $nativePs -Verb RunAs -ArgumentList @('-NoProfile','-EncodedCommand',$encoded) -PassThru
    if (!$process.WaitForExit(180000)) { Write-Warning 'Setup timed out; using standard speech.'; exit 1 }
    exit $process.ExitCode
} catch { Write-Warning $_.Exception.Message; exit 1 }
