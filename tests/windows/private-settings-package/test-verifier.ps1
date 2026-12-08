# File-only verification tests. Neither bundled executable is launched.
param(
 [Parameter(Mandatory=$true)][string]$Bundle,
 [Parameter(Mandatory=$true)][string]$ExpectedManifestSha256,
 [Parameter(Mandatory=$true)][ValidateSet('x64','arm64')][string]$Architecture,
 [Parameter(Mandatory=$true)][string]$Receipt
)
$ErrorActionPreference='Stop'
if ($PSVersionTable.PSVersion.Major -ne 5 -or $PSVersionTable.PSVersion.Minor -ne 1) { throw 'Actual PS5.1 required' }
if ([System.Runtime.InteropServices.RuntimeInformation, mscorlib]::OSArchitecture.ToString().ToLowerInvariant() -ne $Architecture -or [System.Runtime.InteropServices.RuntimeInformation, mscorlib]::ProcessArchitecture.ToString().ToLowerInvariant() -ne $Architecture) { throw 'Native PS5.1 architecture required' }
$p=Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'approved-input.json') | ConvertFrom-Json
if ($p.state -cne 'approved-exact-integrated-source') { throw 'Pending input' }
$source=(git rev-parse HEAD).Trim()
if ($LASTEXITCODE -ne 0 -or $source -cne $env:GITHUB_SHA) { throw 'Wrong checkout' }
$verifier=Join-Path $PSScriptRoot 'verify-bundle.ps1'
$verifierHash=(Get-FileHash -Algorithm SHA256 -LiteralPath $verifier).Hash
if ((Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $Bundle 'verify-bundle.ps1')).Hash -ne $verifierHash) { throw 'Wrong verifier hash' }
$engine=Join-Path $PSHOME 'powershell.exe'
$root=Join-Path $env:RUNNER_TEMP ('settings-verifier-'+[Guid]::NewGuid().ToString('N'))
[void](New-Item -ItemType Directory -Path $root)
function Wrong-Hex([string]$Value) {
 $first=if ($Value.Substring(0,1) -eq '0') {'1'} else {'0'}
 return ($first+$Value.Substring(1))
}
function Verify-Case([string]$Name,[string]$Directory,[hashtable]$Overrides,[string]$ExpectedError) {
 $values=@{Bundle=$Directory;ExpectedSource=$source;ExpectedImplementation=$p.implementation_sha;ExpectedCommon=$p.common_sha;ExpectedLockSha256=$p.cargo_lock_sha256;ExpectedManifestSha256=$ExpectedManifestSha256;Architecture=$Architecture}
 foreach ($key in $Overrides.Keys) { $values[$key]=$Overrides[$key] }
 $argv=@()
 foreach ($key in @('Bundle','ExpectedSource','ExpectedImplementation','ExpectedCommon','ExpectedLockSha256','ExpectedManifestSha256','Architecture')) {
  $argv+=@("-$key",[string]$values[$key])
 }
 # Execute only the repository's file verifier in a fresh PowerShell.
 $previous=$ErrorActionPreference
 try {
  $ErrorActionPreference='Continue'
  $output=(& $engine -NoLogo -NoProfile -NonInteractive -File $verifier @argv 2>&1 | Out-String)
  $code=$LASTEXITCODE
 } finally { $ErrorActionPreference=$previous }
 if ([string]::IsNullOrEmpty($ExpectedError)) {
  if ($code -ne 0 -or $output -notmatch 'Verified private build only; applications not launched') { throw "$Name valid verification failed: $output" }
 } else {
  if ($code -eq 0 -or $output -notmatch [regex]::Escape($ExpectedError) -or $output -match 'Verified private build only; applications not launched') { throw "$Name wrong refusal or exit: $code $output" }
 }
 [pscustomobject]@{case=$Name;exit_code=$code;expected_error=$ExpectedError;result='PASS'}
}
function Copy-Case([string]$Name) {
 $dir=Join-Path $root $Name
 [void](New-Item -ItemType Directory -Path $dir)
 foreach ($member in (Get-ChildItem -File -LiteralPath $Bundle)) { Copy-Item -LiteralPath $member.FullName -Destination $dir }
 return $dir
}
$otherArch=if ($Architecture -ceq 'arm64') {'x64'} else {'arm64'}
$results=@()
try {
 $results+=Verify-Case 'original-valid' $Bundle @{} ''
 $results+=Verify-Case 'wrong-manifest-digest' $Bundle @{ExpectedManifestSha256=(Wrong-Hex $ExpectedManifestSha256)} 'Manifest digest mismatch'
 $results+=Verify-Case 'wrong-source' $Bundle @{ExpectedSource=(Wrong-Hex $source)} 'Wrong manifest identity or scope'
 $results+=Verify-Case 'wrong-implementation' $Bundle @{ExpectedImplementation=(Wrong-Hex $p.implementation_sha)} 'Wrong manifest identity or scope'
 $results+=Verify-Case 'wrong-common' $Bundle @{ExpectedCommon=(Wrong-Hex $p.common_sha)} 'Wrong manifest identity or scope'
 $results+=Verify-Case 'wrong-lock' $Bundle @{ExpectedLockSha256=(Wrong-Hex $p.cargo_lock_sha256)} 'Wrong manifest identity or scope'
 $results+=Verify-Case 'wrong-architecture-pin' $Bundle @{Architecture=$otherArch} 'Wrong manifest identity or scope'
 $dir=Copy-Case 'unexpected-member'
 [IO.File]::WriteAllText((Join-Path $dir 'unexpected.txt'),'synthetic')
 $results+=Verify-Case 'unexpected-member' $dir @{} 'Unexpected inventory'
 $dir=Copy-Case 'missing-member'
 Remove-Item -LiteralPath (Join-Path $dir 'okur-ui.exe')
 $results+=Verify-Case 'missing-member' $dir @{} 'Unexpected inventory'
 $dir=Copy-Case 'member-corruption'
 [IO.File]::AppendAllText((Join-Path $dir 'settings.toml'),'# synthetic corruption')
 $results+=Verify-Case 'member-corruption' $dir @{} 'Digest mismatch: settings.toml'
 # Reach the actual machine check, independent of the earlier digest
 # gate, with non-runnable synthetic PE headers in disposable copies.
 foreach ($name in @('okur.exe','okur-ui.exe')) {
  $dir=Copy-Case ('wrong-pe-'+$name)
  $file=Join-Path $dir $name
  $bytes=New-Object byte[] 128
  $bytes[0]=0x4d; $bytes[1]=0x5a; $bytes[0x3c]=0x40
  $bytes[0x40]=0x50; $bytes[0x41]=0x45
  $machine=if ($Architecture -ceq 'arm64') {0x8664} else {0xaa64}
  [Array]::Copy([BitConverter]::GetBytes([uint16]$machine),0,$bytes,0x44,2)
  $bytes[0x58]=0x0b; $bytes[0x59]=0x02
  [IO.File]::WriteAllBytes($file,$bytes)
  $manifestPath=Join-Path $dir 'build-manifest.json'
  $manifest=Get-Content -Raw -LiteralPath $manifestPath | ConvertFrom-Json
  $digest=(Get-FileHash -Algorithm SHA256 -LiteralPath $file).Hash.ToLowerInvariant()
  $manifest.members.PSObject.Properties[$name].Value=$digest
  if ($name -ceq 'okur.exe') { $manifest.executable_sha256=$digest } else { $manifest.ui_executable_sha256=$digest }
  $manifest | ConvertTo-Json -Depth 8 | Set-Content -Encoding UTF8 -LiteralPath $manifestPath
  $hash=(Get-FileHash -Algorithm SHA256 -LiteralPath $manifestPath).Hash
  $results+=Verify-Case ('wrong-pe-'+$name) $dir @{ExpectedManifestSha256=$hash} 'Incorrect native machine'
 }
 $results+=Verify-Case 'original-still-valid' $Bundle @{} ''
 if ($results.Count -ne 13 -or @($results | Where-Object {$_.result -cne 'PASS'}).Count) { throw 'Incomplete verifier cases' }
 [ordered]@{scope='verification-only; no application launched';source=$source;implementation=$p.implementation_sha;common=$p.common_sha;lock_sha256=$p.cargo_lock_sha256;manifest_sha256=$ExpectedManifestSha256;verifier_sha256=$verifierHash;architecture=$Architecture;ps_version=$PSVersionTable.PSVersion.ToString();cases=$results} | ConvertTo-Json -Depth 6 | Set-Content -Encoding UTF8 -LiteralPath $Receipt
 Get-Content -LiteralPath $Receipt
} finally { Remove-Item -LiteralPath $root -Recurse -Force }
