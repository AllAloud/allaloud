# Seal only synthetic diagnostic files produced by the current job.
param([Parameter(Mandatory)][ValidateSet('x64','arm64')][string]$Architecture)
$ErrorActionPreference = 'Stop'
$dir = (New-Item -ItemType Directory -Force diagnostics).FullName
$manifest = Get-Content -Raw target/release/native-build.json | ConvertFrom-Json -AsHashtable
if ($manifest.commit -cne $env:GITHUB_SHA) { throw 'Unverified diagnostic source' }
$machine = if ($Architecture -eq 'arm64') { 43620 } else { 34404 }
if ($manifest.machine -ne $machine) { throw 'Wrong artifact machine' }
$files = [ordered]@{}
foreach ($file in Get-ChildItem $dir -File -Recurse) {
    $relative = [IO.Path]::GetRelativePath($dir,$file.FullName).Replace('\','/')
    if ($relative -eq 'qualification-evidence.json') { continue }
    $files[$relative] = (Get-FileHash $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
}
$nativeArchitecture = [Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString().ToLowerInvariant()
$processArchitecture = [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture.ToString().ToLowerInvariant()
$os = Get-CimInstance Win32_OperatingSystem
@{
    schema=1; commit=$env:GITHUB_SHA; run_id=$env:GITHUB_RUN_ID; run_attempt=$env:GITHUB_RUN_ATTEMPT
    architecture=$Architecture; os_architecture=$nativeArchitecture; shell_architecture=$processArchitecture
    os_build=$os.BuildNumber; os_version=$os.Version; image=$env:ImageVersion
    session=(Get-Process -Id $PID).SessionId; interactive=[Environment]::UserInteractive
    compiled_commit=$manifest.compiled_commit; build_inputs=$manifest.build_inputs; machine=$manifest.machine
    compiler=$manifest.rust; executable_hashes=$manifest.files; build_profile='release'
    files=$files
} | ConvertTo-Json -Depth 8 | Set-Content -Encoding utf8 (Join-Path $dir 'qualification-evidence.json')
if ($nativeArchitecture -ne $Architecture) { throw 'Host architecture does not match requested target' }
