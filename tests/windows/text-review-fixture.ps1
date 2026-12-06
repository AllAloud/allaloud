# Native RichEdit qualification. Only fixed synthetic text is journaled.
param([Parameter(Mandatory)][string]$Journal)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'fixture-journal.ps1')
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$form=[Windows.Forms.Form]::new()
$form.Text='AllAloud Text Review CI'
$form.ClientSize=[Drawing.Size]::new(620,350)
$form.KeyPreview=$true
$edit=[Windows.Forms.RichTextBox]::new()
$edit.AccessibleName='Synthetic Unicode editor'
$edit.Location=[Drawing.Point]::new(20,20)
$edit.Size=[Drawing.Size]::new(560,210)
$edit.Multiline=$true
$edit.WordWrap=$false
$edit.TabIndex=0
$edit.Text="First line`nA😀é אב نَ`nLast line"
$edit.ClearUndo()
$readonly=[Windows.Forms.TextBox]::new()
$readonly.AccessibleName='Synthetic readonly editor'
$readonly.Text='Immutable synthetic text'
$readonly.ReadOnly=$true
$readonly.Location=[Drawing.Point]::new(20,250)
$readonly.Size=[Drawing.Size]::new(500,30)
$readonly.TabIndex=1
$edit.Add_GotFocus({Write-FixtureEvent 'focus' 'edit'})
$readonly.Add_GotFocus({Write-FixtureEvent 'focus' 'readonly'})
$readonly.Add_TextChanged({Write-FixtureEvent 'unexpected-change' 'readonly'})
# F8 is a fixture-local checkpoint, not an edit or a reader operation.
# Read actual control state after the independently delivered preceding key.
$form.Add_KeyDown({
    param($sender,$event)
    if ($event.KeyCode -eq 'F8') {
        $event.SuppressKeyPress=$true
        $control=if ($edit.Focused) {$edit} elseif ($readonly.Focused) {$readonly} else {$null}
        if (!$control) {
            Write-FixtureEvent 'snapshot' 'unknown'
            return
        }
        $name=if ($edit.Focused) {'edit'} else {'readonly'}
        $state=@{text=$control.Text; start_utf16=$control.SelectionStart;
            length_utf16=$control.SelectionLength; selected=$control.SelectedText}
        Write-FixtureEvent 'snapshot' $name ($state | ConvertTo-Json -Compress)
    }
})
# Independent application delivery evidence for known synthetic clipboard chords.
# Do not replace the control's native handling or record unrelated typing.
$form.Add_KeyDown({
    param($sender,$event)
    if ($edit.Focused -and $event.Control -and $event.KeyCode -in @('C','X','V')) {
        Write-FixtureEvent 'clipboard-key-down' 'edit' ([string]$event.KeyCode)
    }
})
$form.Add_KeyUp({
    param($sender,$event)
    if ($edit.Focused -and $event.Control -and $event.KeyCode -in @('C','X','V')) {
        Write-FixtureEvent 'clipboard-key-up' 'edit' ([string]$event.KeyCode)
    }
})
$form.Controls.AddRange(@($edit,$readonly))
$form.Add_Shown({
    $form.Activate()
    [void]$edit.Focus()
    Write-FixtureEvent 'ready' 'edit'
})
$timer=[Windows.Forms.Timer]::new()
$timer.Interval=240000
$timer.Add_Tick({$form.Close()})
$timer.Start()
[void]$form.ShowDialog()
