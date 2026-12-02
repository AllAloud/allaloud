$ErrorActionPreference = 'Stop'
function Get-NativeBuildInputs {
    # Include source, lockfiles, toolchain, embedded resource candidates, and
    # checkout normalization. No harness scripts or docs enter native builds.
    $tree = & git ls-tree HEAD -- Cargo.toml Cargo.lock rust-toolchain.toml .cargo .gitattributes crates corpus packaging README.md LICENSE NOTICE tests/windows/build-inputs.ps1 tests/windows/native-artifact.ps1
    if ($LASTEXITCODE -ne 0 -or !$tree) { throw 'Cannot identify native build inputs' }
    $identity = ($tree -join "\n") + "\nrelease --locked --bin okur --bin okur-ui --bin okur-lab;incremental=0;schema=2"
    $bytes = [Text.Encoding]::UTF8.GetBytes($identity)
    [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant()
}
