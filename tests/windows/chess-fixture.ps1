# Independently authored synthetic two-square board, notation and explorer panes.
# This is not BlindBase and is not evidence of its compatibility.
param([Parameter(Mandatory)][string]$Journal,[switch]$HideNotation)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'fixture-journal.ps1')
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$form=[Windows.Forms.Form]::new()
$form.Text='AllAloud Chess CI'
$form.ClientSize=[Drawing.Size]::new(560,300)
$form.KeyPreview=$true
$script:piece='e2'
$script:cursor='e2'
$script:selected=$false
$script:moveNumber=0
$board=[Windows.Forms.Button]::new()
$board.Text='e2 white pawn'
$board.AccessibleName='e2 white pawn'
$board.Location=[Drawing.Point]::new(20,20)
$board.Size=[Drawing.Size]::new(220,35)
$board.TabIndex=0
$notation=[Windows.Forms.ListBox]::new()
$notation.AccessibleName='Synthetic notation'
$notation.Location=[Drawing.Point]::new(260,20)
$notation.Size=[Drawing.Size]::new(260,100)
$notation.TabIndex=1
$notation.Visible=!$HideNotation
$explorer=[Windows.Forms.ListBox]::new()
$explorer.AccessibleName='Synthetic explorer'
$explorer.Location=[Drawing.Point]::new(260,145)
$explorer.Size=[Drawing.Size]::new(260,100)
$explorer.TabIndex=2
[void]$explorer.Items.Add('e4 synthetic opening')
[void]$explorer.Items.Add('d4 synthetic opening')
$explorer.SelectedIndex=0
function Update-Board {
    $label=if ($script:cursor -eq $script:piece) {"$($script:cursor) white pawn"} else {"$($script:cursor) empty"}
    $board.Text=$label
    $board.AccessibleName=$label
    Write-FixtureEvent 'board-cursor' 'board' $script:cursor
}
function Notify-Move([string]$Source,$Control) {
    # This local fixture records causal move number independently. Production
    # providers may not expose that identity; do not infer it from equal text.
    try {
        $raised=$Control.AccessibilityObject.RaiseAutomationNotification(
            [Windows.Forms.Automation.AutomationNotificationKind]::ActionCompleted,
            [Windows.Forms.Automation.AutomationNotificationProcessing]::ImportantAll,
            'White pawn e2 to e4')
        Write-FixtureEvent 'move-notification' $Source "$($script:moveNumber):$raised"
    } catch {Write-FixtureEvent 'notification-unavailable' $Source}
}
$board.Add_GotFocus({Write-FixtureEvent 'focus' 'board'})
$notation.Add_GotFocus({Write-FixtureEvent 'focus' 'notation'})
$explorer.Add_GotFocus({Write-FixtureEvent 'focus' 'explorer'})
$notation.Add_SelectedIndexChanged({
    if ($notation.SelectedIndex -ge 0) {Write-FixtureEvent 'notation-selection' 'notation' ([string]$notation.SelectedItem)}
})
$explorer.Add_SelectedIndexChanged({
    if ($explorer.SelectedIndex -ge 0) {Write-FixtureEvent 'explorer-selection' 'explorer' ([string]$explorer.SelectedItem)}
})
$board.Add_Click({
    if ($script:cursor -eq 'e2' -and $script:piece -eq 'e2' -and !$script:selected) {
        $script:selected=$true
        Write-FixtureEvent 'piece-selected' 'board' 'e2'
    } elseif ($script:cursor -eq 'e4' -and $script:selected -and $script:piece -eq 'e2') {
        $script:piece='e4'
        $script:selected=$false
        $script:moveNumber++
        Update-Board
        Write-FixtureEvent 'move' 'board' "$($script:moveNumber):e2e4"
        if (!$HideNotation) {
            [void]$notation.Items.Add('1. e4')
            $notation.SelectedIndex=0
            Notify-Move 'notation' $notation
        }
        Notify-Move 'board' $board
    }
})
$board.Add_PreviewKeyDown({
    param($sender,$event)
    if ($event.KeyCode -in @('Up','Down','Home')) {$event.IsInputKey=$true}
})
$form.Add_KeyDown({
    param($sender,$event)
    if ($board.Focused -and $event.KeyCode -eq 'Home') {
        # Explicit rewind; retain moveNumber as a monotonic action identity.
        $script:piece='e2'
        $script:cursor='e2'
        $script:selected=$false
        if (!$HideNotation) {$notation.Items.Clear()}
        Update-Board
        Write-FixtureEvent 'rewind' 'board' 'e2'
        $event.SuppressKeyPress=$true
    } elseif ($board.Focused -and $event.KeyCode -in @('Up','Down')) {
        $script:cursor=if ($event.KeyCode -eq 'Up') {'e4'} else {'e2'}
        Update-Board
        $event.SuppressKeyPress=$true
    }
})
$form.Controls.AddRange(@($board,$notation,$explorer))
$form.Add_Shown({
    $form.Activate()
    [void]$board.Focus()
    Write-FixtureEvent 'ready' 'board' 'e2'
})
$timer=[Windows.Forms.Timer]::new()
$timer.Interval=120000
$timer.Add_Tick({$form.Close()})
$timer.Start()
[void]$form.ShowDialog()
