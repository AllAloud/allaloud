$ErrorActionPreference = 'Stop'
$p = Get-Content -Raw -LiteralPath 'tests/windows/private-settings-package/approved-input.json' | ConvertFrom-Json
if ($p.state -cne 'approved-exact-integrated-source') { throw 'No approved integrated source' }
foreach ($v in @($p.implementation_sha,$p.common_sha)) {
    if ($v -cnotmatch '^[0-9a-f]{40}$') { throw 'Invalid source pin' }
}
if ($p.cargo_lock_sha256 -cnotmatch '^[0-9a-f]{64}$') { throw 'Invalid lock pin' }
if ($p.settings_host_test_filter -cnotmatch '^[A-Za-z0-9_:]+$' -or
    !$p.settings_host_test_names.Count -or
    @($p.settings_host_test_names | Where-Object { $_ -cnotmatch '^[A-Za-z0-9_:]+$' }).Count) { throw 'Missing reviewed non-playback settings host tests' }
if (@($p.settings_host_test_names | Sort-Object -Unique).Count -ne $p.settings_host_test_names.Count) { throw 'Duplicate test names' }
if ($p.catalog_test_count -lt 7 -or $p.core_test_count -lt 4 -or $p.runtime_test_count -lt 6 -or $p.native_owner_test_count -lt 4 -or $p.reconciled_compatibility_test_count -lt 3 -or $p.reconciled_foreground_test_count -lt 4 -or $p.reconciled_queue_test_count -lt 2 -or $p.reconciled_queue_ignored_count -lt 2 -or $p.reconciled_pcm_test_count -lt 1 -or [string]::IsNullOrWhiteSpace($p.reviewed_cli_contract)) { throw 'Missing reviewed qualification contract' }
if ($p.private_marker_name -cne 'allaloud-private-selected-settings.marker' -or $p.private_marker_ascii -cne ("allaloud-private-selected-settings-v1" + [char]10)) { throw 'Wrong private marker contract' }
if ($p.reviewed_cli_contract -cne 'qualify-native-settings --render-endpoint --private-settings <absolute existing private fixture directory>') { throw 'Unexpected CLI contract' }
if ((git rev-parse HEAD).Trim() -cne $env:GITHUB_SHA) { throw 'Wrong checkout' }
if ((git rev-parse HEAD^).Trim() -cne $p.implementation_sha) { throw 'Seal must be direct child of approved implementation' }
git merge-base --is-ancestor $p.common_sha $p.implementation_sha
if ($LASTEXITCODE -ne 0) { throw 'Wrong common ancestor' }
$changed = @(git diff --name-only HEAD^ HEAD)
if ($LASTEXITCODE -ne 0 -or !$changed.Count -or @($changed | Where-Object {
    $_ -cne '.github/workflows/windows-private-settings-package.yml' -and $_ -cnotmatch '^tests/windows/private-settings-package/[^/]+$'
}).Count) { throw 'Unexpected non-packaging delta' }
if ((Get-FileHash -Algorithm SHA256 -LiteralPath Cargo.lock).Hash -ne $p.cargo_lock_sha256) { throw 'Lock mismatch' }
$p
