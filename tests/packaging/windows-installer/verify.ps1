param([Parameter(Mandatory)][string]$Output)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type @'
using System.Runtime.InteropServices;
public static class AllAloudInstallerSafety {
 [DllImport("user32.dll", SetLastError=true)] public static extern bool SystemParametersInfo(uint action, uint param, out bool value, uint flags);
 [DllImport("user32.dll")] public static extern System.IntPtr GetForegroundWindow();
 [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(System.IntPtr window, out uint processId);
}
'@
$install = Join-Path $env:LOCALAPPDATA 'Programs\AllAloud Private Beta'
$profile = Join-Path $env:LOCALAPPDATA 'AllAloud-Private-Beta\profile'
$menu = Join-Path ([Environment]::GetFolderPath('Programs')) 'AllAloud Private Beta'
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\AllAloudPrivateBeta'
$setup = Join-Path $Output 'AllAloud-private-beta-x64-Setup.exe'
$fixture = Join-Path $Output 'installer-revision-0-test-fixture.exe'
$testRoot = Join-Path $env:LOCALAPPDATA 'AllAloud-Private-Beta'
foreach ($p in @($install,$testRoot,$menu,$key)) { if (Test-Path $p) { throw "Expected a fresh disposable host: $p exists" } }
function SafetySnapshot {
    $spi = $false
    if (![AllAloudInstallerSafety]::SystemParametersInfo(0x46,0,[ref]$spi,0)) { throw 'SPI read failed' }
    $values = [ordered]@{ spi_screenreader=$spi }
    foreach ($hive in @('HKCU:','HKLM:')) {
        $run = "$hive\Software\Microsoft\Windows\CurrentVersion\Run"
        foreach ($name in @('AllAloud','AllAloudPrivateBeta')) {
            $values["$hive-$name"] = (Get-ItemProperty -LiteralPath $run -Name $name -ErrorAction SilentlyContinue).$name
        }
    }
    $values['machine_registration'] = Test-Path 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Accessibility\ATs\AllAloud'
    $values['machine_uninstall'] = Test-Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\AllAloudPrivateBeta'
    $values['startup_links'] = @(Get-ChildItem ([Environment]::GetFolderPath('Startup')) -ErrorAction SilentlyContinue | Where-Object Name -Match 'AllAloud' | Select-Object -ExpandProperty Name)
    return ($values | ConvertTo-Json -Compress)
}
$baseline = SafetySnapshot
function OwnedProcesses {
    return @(Get-Process AllAloud,AllAloudUI,AllAloudLauncher -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith("$install\",[StringComparison]::OrdinalIgnoreCase) })
}
function WaitFor([scriptblock]$Test,[string]$Message,[int]$Seconds=30) {
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    do { $v = & $Test; if ($v) { return $v }; Start-Sleep -Milliseconds 200 } while ([DateTime]::UtcNow -lt $deadline)
    throw $Message
}
function WindowFor([int]$ProcessId) {
    $cond = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ProcessIdProperty,$ProcessId)
    [System.Windows.Automation.AutomationElement]::RootElement.FindFirst([System.Windows.Automation.TreeScope]::Children,$cond)
}
function WindowsFor([int]$ProcessId) {
    $cond = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ProcessIdProperty,$ProcessId)
    @([System.Windows.Automation.AutomationElement]::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children,$cond))
}
function Controls($Window) {
    @($Window.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition))
}
function Button($Window,[string]$Pattern,[bool]$Enabled=$true) {
    @(Controls $Window | Where-Object { $_.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button -and !$_.Current.IsOffscreen -and $_.Current.Name -match $Pattern -and (!$Enabled -or $_.Current.IsEnabled) }) | Select-Object -First 1
}
function WizardPrimaryButton($Window,[string]$Pattern) {
    # NSIS native wizard's forward action is control ID 1. The standard
    # top-level caption Close button also has a visible accessible name,
    # so it must never be mistaken for the wizard's Finish.
    @(Controls $Window | Where-Object {
        $_.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button -and
        $_.Current.AutomationId -eq '1' -and $_.Current.IsEnabled -and
        !$_.Current.IsOffscreen -and $_.Current.Name -match $Pattern
    }) | Select-Object -First 1
}
function InvokeButton($Button) {
    if (!$Button) { throw 'Required accessible button missing' }
    $Button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}
function AssertIdle([string]$Stage) {
    if ((OwnedProcesses).Count -ne 0) { throw "$Stage unexpectedly running AllAloud" }
    if ((SafetySnapshot) -cne $baseline) { throw "$Stage changed autostart, machine registration or SPI" }
}
function VerifyInstalled {
    $m = Get-Content -Raw "$install\INSTALLER-MANIFEST.json" | ConvertFrom-Json
    if ($m.reader_source_commit -ne '867decb0163aa516212d1e97485c0db0b04fbdd2' -or $m.architecture -ne 'x64') { throw 'Wrong source receipt' }
    foreach ($f in $m.files.PSObject.Properties) {
        if ((Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $install $f.Name)).Hash.ToLowerInvariant() -ne $f.Value) { throw "Installed file mismatch: $($f.Name)" }
    }
    $lnk = Join-Path $menu 'AllAloud Private Beta.lnk'
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut($lnk)
    if ($shortcut.TargetPath -ne "$install\AllAloudLauncher.exe" -or $shortcut.Arguments) { throw 'Shortcut is not the native no-console launcher' }
    if ((Get-ItemProperty $key).InstallLocation -ne $install) { throw 'Wrong per-user uninstall entry' }
    return $lnk
}
function Silent([string]$Exe,[bool]$Success) {
    $p = Start-Process -FilePath $Exe -ArgumentList '/S' -PassThru -Wait
    if (($p.ExitCode -eq 0) -ne $Success) { throw "Unexpected setup code $($p.ExitCode) for $Exe" }
}
function GuardedUninstall {
    # NSIS uninstallers normally copy themselves and return the parent's
    # exit status before the temp child exits. Reproduce the documented copy
    # to obtain the guarded child's actual exit code.
    $tempDir = Join-Path $env:RUNNER_TEMP ("guarded-uninstall-" + [guid]::NewGuid().ToString('N'))
    $null = New-Item -ItemType Directory -Path $tempDir
    $copy = Join-Path $tempDir 'Uninstall.exe'
    Copy-Item -LiteralPath "$install\Uninstall.exe" -Destination $copy
    try {
        $p = Start-Process -FilePath $copy -ArgumentList "/S _?=$install" -PassThru -Wait
        if ($p.ExitCode -ne 2) { throw "Running-instance uninstaller guard returned $($p.ExitCode), expected 2" }
    } finally {
        Remove-Item -LiteralPath $tempDir -Recurse -Force
    }
}
function OpenCenter([string]$Shortcut) {
    $launched = Start-Process -FilePath $Shortcut -PassThru
    if ($launched) { Write-Host "NATIVE_CONTROL_CENTER shortcut launch pid=$($launched.Id)" }
    else { Write-Host 'NATIVE_CONTROL_CENTER shortcut launch returned no process handle' }
    try {
        $window = WaitFor {
            $owned = @(OwnedProcesses)
            foreach ($p in $owned | Where-Object ProcessName -eq 'AllAloudLauncher') {
                foreach ($w in @(WindowsFor $p.Id)) {
                    if (!$w.Current.IsOffscreen -and $w.Current.Name -eq 'AllAloud Private Beta') {
                        $text = @(Controls $w | Where-Object { $_.Current.ControlType -eq [System.Windows.Automation.ControlType]::Text } | ForEach-Object { $_.Current.Name })
                        throw "Native launcher refused startup safely: $($text -join '; ')"
                    }
                }
            }
            foreach ($p in $owned | Where-Object ProcessName -eq 'AllAloudUI') {
                foreach ($w in @(WindowsFor $p.Id)) {
                    if (!$w.Current.IsOffscreen -and $w.Current.Name -eq 'AllAloud Control Center') { return $w }
                }
            }
            return $null
        } 'Native Control Center did not open' 60
    } catch {
        $candidateProcesses = @(Get-Process AllAloud,AllAloudUI,AllAloudLauncher -ErrorAction SilentlyContinue)
        foreach ($p in $candidateProcesses) {
            $owned = $p.Path -and $p.Path.StartsWith("$install\",[StringComparison]::OrdinalIgnoreCase)
            Write-Host "NATIVE_CONTROL_CENTER diagnostic pid=$($p.Id) name=$($p.ProcessName) owned=$owned"
            if ($owned) {
                foreach ($w in @(WindowsFor $p.Id)) {
                    Write-Host "NATIVE_CONTROL_CENTER diagnostic window=$($w.Current.Name) offscreen=$($w.Current.IsOffscreen)"
                }
            }
        }
        if ($launched) {
            $launched.Refresh()
            if ($launched.HasExited) { Write-Host "NATIVE_CONTROL_CENTER shortcut process exit=$($launched.ExitCode)" }
        }
        Write-Host "NATIVE_CONTROL_CENTER diagnostic isolated_parent=$(Test-Path $testRoot) profile_marker=$(Test-Path "$profile\.allaloud-isolated-preview")"
        throw
    }
    $start = Button $window '^Start AllAloud Session$' $false
    $stop = Button $window '^Stop Session$' $false
    $emergency = Button $window '^Emergency Stop \(Fail-Open\)$'
    if (!$start -or !$stop -or $stop.Current.IsEnabled -or !$emergency) { throw 'OFF-state controls are not correct' }
    $labels = @(Controls $window | ForEach-Object { $_.Current.Name })
    if (!($labels -match 'Off by default|No live reader|Starts Off')) { throw 'No accessible OFF-state status' }
    if ((SafetySnapshot) -cne $baseline) { throw 'Ordinary launcher changed protected system state' }
    # Emergency Stop while still OFF; never activate actual reading on a hosted runner.
    InvokeButton $emergency
    Start-Sleep -Milliseconds 350
    $newStop = Button $window '^Stop Session$' $false
    if (!$newStop -or $newStop.Current.IsEnabled -or (SafetySnapshot) -cne $baseline) { throw 'Emergency stop did not remain fail-open' }
    Write-Host 'NATIVE_CONTROL_CENTER off_status start stop_disabled emergency_stop_off'
    return $window
}
function CloseCenter($Window) {
    # The hosted desktop can place Done below the settings viewport. Close
    # through the accessible native window action if it is not visible.
    $done = Button $Window '^Done$'
    if ($done) {
        InvokeButton $done
        Write-Host 'NATIVE_CONTROL_CENTER Done'
    } else {
        $Window.GetCurrentPattern([System.Windows.Automation.WindowPattern]::Pattern).Close()
        Write-Host 'NATIVE_CONTROL_CENTER native window Close'
    }
    $null = WaitFor { (OwnedProcesses).Count -eq 0 } 'Control Center or launcher failed to retire' 30
    AssertIdle 'Control Center close'
}
function WizardState($Process,[string]$Stage) {
    $Process.Refresh()
    if ($Process.HasExited) {
        Write-Host "NATIVE_SETUP $Stage exited code=$($Process.ExitCode)"
        return
    }
    $w = WindowFor $Process.Id
    if (!$w) { Write-Host "NATIVE_SETUP $Stage process alive without top-level window"; return }
    $buttons = @(Controls $w | Where-Object { $_.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button } | ForEach-Object {
        "$($_.Current.Name) enabled=$($_.Current.IsEnabled) offscreen=$($_.Current.IsOffscreen) id=$($_.Current.AutomationId)"
    })
    Write-Host "NATIVE_SETUP $Stage window=$($w.Current.Name) buttons=$($buttons -join '; ')"
}
function FinishSetup($Process,$Finish) {
    InvokeButton $Finish
    if (!$Process.WaitForExit(4000)) {
        # On Win32 MUI, a provider's Invoke can return while the Finish
        # control remains visible. Exercise the actual keyboard path rather
        # than terminate a running installer or substitute a silent test.
        WizardState $Process 'after Finish Invoke'
        $w = WindowFor $Process.Id
        $visibleFinish = if ($w) { WizardPrimaryButton $w '^(&?Finish|&?Close)$' }
        if ($visibleFinish) {
            $visibleFinish.SetFocus()
            [uint32]$foregroundPid = 0
            $null = [AllAloudInstallerSafety]::GetWindowThreadProcessId([AllAloudInstallerSafety]::GetForegroundWindow(), [ref]$foregroundPid)
            if ($foregroundPid -ne $Process.Id) { throw "Refused keyboard fallback to unexpected foreground process $foregroundPid" }
            Write-Host 'NATIVE_SETUP accessible Finish keyboard Enter fallback'
            (New-Object -ComObject WScript.Shell).SendKeys('{ENTER}')
        }
    }
    if (!$Process.WaitForExit(20000)) {
        WizardState $Process 'timed out after Finish'
        throw 'Interactive native Setup did not exit after accessible Finish'
    }
    if ($Process.ExitCode -ne 0) {
        WizardState $Process 'failed after Finish'
        throw "Interactive native Setup exited with code $($Process.ExitCode)"
    }
}
# Actual native wizard via accessible Win32 controls, not silent-only qualification.
$p = Start-Process -FilePath $fixture -PassThru
try {
    $window = WaitFor { WindowFor $p.Id } 'Setup window did not open' 30
    $next = WaitFor { WizardPrimaryButton $window '^(&?Next)' } 'Welcome Next unavailable' 30
    WizardState $p 'welcome'
    InvokeButton $next
    $agree = WaitFor { WizardPrimaryButton $window '^(&?I Agree)' } 'Visible license acceptance unavailable' 30
    WizardState $p 'license'
    InvokeButton $agree
    # Modern UI license action starts installation directly. If a separate Install
    # action is present, invoke it, then explicitly click accessible Finish.
    $finish = WaitFor { WizardPrimaryButton $window '^(&?Finish|&?Close)$' } 'Setup Finish unavailable' 45
    WizardState $p 'finish'
    if (!(Test-Path "$install\INSTALLER-MANIFEST.json")) { throw 'Wizard reached Finish without installed manifest' }
    FinishSetup $p $finish
    Write-Host 'NATIVE_SETUP welcome license finish via UI Automation'
    AssertIdle 'Initial installation'
    $lnk = VerifyInstalled
    if ((Get-ItemProperty $key).DisplayVersion -ne '0.1.0-beta-setup-0') { throw 'Previous setup revision fixture mismatch' }
    $window = OpenCenter $lnk
    if (!(Test-Path "$profile\.allaloud-isolated-preview")) { throw 'Isolated profile marker absent' }
    Silent $setup $false
    GuardedUninstall
    $null = VerifyInstalled
    if (!(Test-Path "$profile\.allaloud-isolated-preview")) { throw 'Running-instance guard damaged profile' }
    Write-Host 'RUNNING_GUARDS install and uninstall refused without touching installed files'
    CloseCenter $window
    # The exact admitted reader allows only settings.toml and its own marker
    # and lock. Use a known-valid settings fixture, not a foreign file.
    $profileSettings = Join-Path $profile 'settings.toml'
    Set-Content -LiteralPath $profileSettings -Value "# Installer preservation test$([char]10)[voice]$([char]10)rate = 2$([char]10)volume = 85" -Encoding ascii
    $settingsHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $profileSettings).Hash
    Silent $setup $true
    AssertIdle 'Upgrade'
    $lnk = VerifyInstalled
    if ((Get-ItemProperty $key).DisplayVersion -ne '0.1.0-beta-setup-1') { throw 'Upgrade did not change setup revision' }
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath $profileSettings).Hash -ne $settingsHash) { throw 'Upgrade did not preserve beta settings bytes' }
    $window = OpenCenter $lnk
    CloseCenter $window
    # Verify restart and per-user uninstall; preserve marked profile deliberately.
    Silent "$install\Uninstall.exe" $true
    $null = WaitFor { !(Test-Path $key) -and !(Test-Path $install) -and !(Test-Path $menu) } 'Install files/shortcuts/uninstall entry not removed' 30
    AssertIdle 'Uninstall'
    if (!(Test-Path "$profile\.allaloud-isolated-preview") -or !(Test-Path $profileSettings) -or (Get-FileHash -Algorithm SHA256 -LiteralPath $profileSettings).Hash -ne $settingsHash) { throw 'Uninstall did not preserve isolated profile and settings bytes' }
    $receipt = [ordered]@{ native_setup_ui=$true; exact_installed_files=$true; startup_off=$true; emergency_stop_while_off=$true; running_install_uninstall_refused=$true; setup_revision_upgrade=$true; restart_profile_preserved=$true; per_user_uninstall=$true; no_spi_autostart_machine_registration_change=$true; actual_reading_activated=$false; physical_screenreader_smart_screen_qualified=$false; setup_sha256=(Get-FileHash -Algorithm SHA256 $setup).Hash.ToLowerInvariant() }
    $receipt | ConvertTo-Json | Set-Content -LiteralPath "$Output\INSTALLER-QUALIFICATION.json" -Encoding utf8
    $receipt | ConvertTo-Json
} finally {
    # Only exact candidate processes, all on disposable runner; never activate them.
    OwnedProcesses | Stop-Process -Force -ErrorAction SilentlyContinue
}
