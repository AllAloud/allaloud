# Independently authored WinForms input oracle. Only synthetic test input is journaled.
param([Parameter(Mandatory)][string]$Journal)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'fixture-journal.ps1')
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$form=[Windows.Forms.Form]::new()
$form.Text='AllAloud Keyboard CI'
$form.ClientSize=[Drawing.Size]::new(460,260)
$form.KeyPreview=$true
$edit=[Windows.Forms.TextBox]::new()
$edit.AccessibleName='Ownership editor'
$edit.Location=[Drawing.Point]::new(20,20)
$edit.Size=[Drawing.Size]::new(400,30)
$edit.TabIndex=0
$button=[Windows.Forms.Button]::new()
$button.Text='Ownership action'
$button.AccessibleName='Ownership action'
$button.Location=[Drawing.Point]::new(20,65)
$button.Size=[Drawing.Size]::new(200,35)
$button.TabIndex=1
$disabled=[Windows.Forms.Button]::new()
$disabled.Text='Disabled action'
$disabled.Enabled=$false
$disabled.Location=[Drawing.Point]::new(20,110)
$disabled.Size=[Drawing.Size]::new(200,35)
$disabled.TabIndex=2
$readOnly=[Windows.Forms.TextBox]::new()
$readOnly.AccessibleName='Readonly editor'
$readOnly.Text='Synthetic readonly text'
$readOnly.ReadOnly=$true
$readOnly.Location=[Drawing.Point]::new(20,155)
$readOnly.Size=[Drawing.Size]::new(400,30)
$readOnly.TabIndex=3
$label=[Windows.Forms.Label]::new()
$label.Text='Ready'
$label.Location=[Drawing.Point]::new(20,205)
$label.AutoSize=$true
$label.AccessibleName='Keyboard status'
function Journal-Selection {
    Write-FixtureEvent 'selection' 'edit' "$($edit.SelectionStart):$($edit.SelectionLength)"
}
$edit.Add_TextChanged({Write-FixtureEvent 'text' 'edit' $edit.Text})
$edit.Add_GotFocus({Write-FixtureEvent 'focus' 'edit'})
$button.Add_GotFocus({Write-FixtureEvent 'focus' 'action'})
$readOnly.Add_GotFocus({Write-FixtureEvent 'focus' 'readonly'})
$readOnly.Add_TextChanged({Write-FixtureEvent 'unexpected-change' 'readonly'})
$disabled.Add_Click({Write-FixtureEvent 'unexpected-activation' 'disabled'})
$button.Add_Click({Write-FixtureEvent 'activation' 'action'})
$form.Add_KeyDown({
    param($sender,$event)
    # Record only this fixture's bounded, known synthetic key vocabulary.
    if ($event.KeyCode -in @('A','B','C','D','Home','End','Left','Right','ShiftKey','ControlKey','Insert','T','F8','Escape')) {
        Write-FixtureEvent 'key-down' 'keyboard' ([string]$event.KeyCode)
    }
    if ($event.KeyCode -eq 'F8') {
        $label.Text='Shortcut activated'
        Write-FixtureEvent 'shortcut' 'status' 'F8'
        $event.SuppressKeyPress=$true
    } elseif ($event.KeyCode -eq 'Escape') {
        $label.Text='Escape activated'
        Write-FixtureEvent 'shortcut' 'status' 'Escape'
        $event.SuppressKeyPress=$true
    }
})
$form.Add_KeyUp({
    param($sender,$event)
    if ($event.KeyCode -in @('A','B','C','D','Home','End','Left','Right','ShiftKey','ControlKey','Insert','T','F8','Escape')) {
        Write-FixtureEvent 'key-up' 'keyboard' ([string]$event.KeyCode)
    }
    if ($edit.Focused) {Journal-Selection}
})
$form.Controls.AddRange(@($edit,$button,$disabled,$readOnly,$label))
$form.Add_Shown({
    $form.Activate()
    [void]$edit.Focus()
    Write-FixtureEvent 'ready' 'edit'
})
$timer=[Windows.Forms.Timer]::new()
$timer.Interval=180000
$timer.Add_Tick({$form.Close()})
$timer.Start()
[void]$form.ShowDialog()
