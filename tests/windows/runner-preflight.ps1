# Diagnostic and narrowly scoped cleanup for disposable GitHub-hosted ARM64 images.
# No registry or security policy modifications. Never dismiss windows on local machines.
if (-not ('AllAloudLabForeground' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class AllAloudLabForeground {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h, int command);
    [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint message, IntPtr w, IntPtr l);
}
'@
}
function Get-LabForeground {
    $handle = [AllAloudLabForeground]::GetForegroundWindow()
    $title = [Text.StringBuilder]::new(512)
    [void][AllAloudLabForeground]::GetWindowText($handle,$title,$title.Capacity)
    $class = [Text.StringBuilder]::new(256)
    [void][AllAloudLabForeground]::GetClassName($handle,$class,$class.Capacity)
    [uint32]$processId = 0
    [void][AllAloudLabForeground]::GetWindowThreadProcessId($handle,[ref]$processId)
    $proc = Get-Process -Id $processId -ErrorAction SilentlyContinue
    @{handle=$handle.ToInt64(); title=$title.ToString(); class=$class.ToString(); pid=$processId; process=$proc.ProcessName; session=$proc.SessionId}
}
$script:LabPreflightAttempts = @{}
function Invoke-LabDesktopPreflight([string]$DiagnosticFile) {
    $foreground = Get-LabForeground
    $action = 'observe'
    $eligible = $env:GITHUB_ACTIONS -eq 'true' -and $env:RUNNER_ENVIRONMENT -eq 'github-hosted'
    $armImage = $env:PROCESSOR_ARCHITECTURE -eq 'ARM64'
    $identity = "$($foreground.pid):$($foreground.handle):$($foreground.title)"
    # The previous implementation sent Escape dozens of times to the same SearchHost.
    # One scoped remediation per exact window identity; observe subsequently, never loop input.
    if ($eligible -and $foreground.session -eq (Get-Process -Id $PID).SessionId -and !$script:LabPreflightAttempts.ContainsKey($identity)) {
        $handle = [IntPtr]$foreground.handle
        # Known runner-images #14069 and #14264, not a general window-closing utility.
        if ($armImage -and $foreground.title -eq 'Microsoft account' -and $foreground.process -in @('WWAHost','ApplicationFrameHost')) {
            $action = 'close-known-privacy-popup'
            if ($foreground.process -eq 'WWAHost') {
                Stop-Process -Id $foreground.pid -Force -ErrorAction Stop
            } else {
                [void][AllAloudLabForeground]::PostMessage($handle,0x10,[IntPtr]::Zero,[IntPtr]::Zero)
            }
        } elseif ($armImage -and (($foreground.process -eq 'StartMenuExperienceHost' -and $foreground.title -in @('Start','')) -or
                  ($foreground.process -eq 'SearchHost' -and $foreground.title -eq 'Search'))) {
            $action = 'dismiss-known-start-or-search'
            # Real Escape to the exactly identified foreground shell window.
            # Posting WM_KEYDOWN did not dismiss these XAML surfaces reliably.
            if ([AllAloudLabForeground]::GetForegroundWindow() -eq $handle) {
                [AllAloudLabForeground]::keybd_event(27,0,0,[UIntPtr]::Zero)
                [AllAloudLabForeground]::keybd_event(27,0,2,[UIntPtr]::Zero)
                Start-Sleep -Milliseconds 250
                if ([AllAloudLabForeground]::GetForegroundWindow() -eq $handle) {
                    [void][AllAloudLabForeground]::ShowWindowAsync($handle,6)
                    $action += '-minimize'
                }
            }
        } elseif ($foreground.process -in @('WindowsTerminal','wsl') -and $foreground.title -match '^(?:[A-Z]:\\Windows\\system32\\)?wsl\.exe$') {
            $action = 'minimize-known-wsl-prompt'
            [void][AllAloudLabForeground]::ShowWindowAsync($handle,6)
        } elseif ($armImage -and $foreground.process -eq 'SystemPropertiesPerformance' -and $foreground.title -in @('System Properties','Performance Options')) {
            $action = 'close-known-runner-settings-popup'
            [void][AllAloudLabForeground]::PostMessage($handle,0x10,[IntPtr]::Zero,[IntPtr]::Zero)
        }
    }
    if ($action -ne 'observe') { $script:LabPreflightAttempts[$identity] = $true }
    @{time=[DateTimeOffset]::UtcNow.ToString('o'); eligible=$eligible; action=$action; foreground=$foreground} |
        ConvertTo-Json -Compress -Depth 4 | Add-Content -Encoding utf8 $DiagnosticFile
    if ($action -ne 'observe') { Start-Sleep -Milliseconds 300 }
    return $action
}
