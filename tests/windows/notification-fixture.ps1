param([string]$Journal='')
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'fixture-journal.ps1')
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$form=[Windows.Forms.Form]::new()
$form.Text='AllAloud Notification CI'
$form.ClientSize=[Drawing.Size]::new(400,130)
$form.StartPosition='CenterScreen'
$send=[Windows.Forms.Button]::new()
$send.Text='Send synthetic update'
$send.Location=[Drawing.Point]::new(20,20)
$send.Size=[Drawing.Size]::new(240,30)
$send.Add_Click({
    $message='Synthetic upload completed'
    try {
        $raised=$send.AccessibilityObject.RaiseAutomationNotification(
            [Windows.Forms.Automation.AutomationNotificationKind]::ActionCompleted,
            [Windows.Forms.Automation.AutomationNotificationProcessing]::ImportantMostRecent,
            $message)
        Write-FixtureEvent 'notification' 'Send synthetic update' ([string]$raised)
    } catch {
        Write-FixtureEvent 'notification-error' 'Send synthetic update' $_.Exception.Message
    }
})
$form.Controls.Add($send)
$form.Add_Shown({ [void]$send.Focus(); $form.Activate() })
$timer=[Windows.Forms.Timer]::new()
$timer.Interval=180000
$timer.Add_Tick({ $form.Close() })
$timer.Start()
[void]$form.ShowDialog()
