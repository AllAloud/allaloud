param([Parameter(Mandatory)][string]$Journal)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'fixture-journal.ps1')
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$form=[Windows.Forms.Form]::new()
$form.Text='AllAloud Protected CI'
$form.ClientSize=[Drawing.Size]::new(420,230)
$plain=[Windows.Forms.TextBox]::new()
$plain.AccessibleName='Synthetic ordinary edit'
$plain.Location=[Drawing.Point]::new(20,20)
$plain.Size=[Drawing.Size]::new(350,30)
$plain.TabIndex=0
$password=[Windows.Forms.TextBox]::new()
$password.AccessibleName='Synthetic protected edit'
$password.UseSystemPasswordChar=$true
$password.Location=[Drawing.Point]::new(20,70)
$password.Size=[Drawing.Size]::new(350,30)
$password.TabIndex=1
$button=[Windows.Forms.Button]::new()
$button.Text='Synthetic submit'
$button.Location=[Drawing.Point]::new(20,120)
$button.TabIndex=2
$plain.Add_GotFocus({Write-FixtureEvent 'focus' 'ordinary'})
$password.Add_GotFocus({Write-FixtureEvent 'focus' 'protected'})
$button.Add_GotFocus({Write-FixtureEvent 'focus' 'submit'})
# The oracle compares protected state locally. Never journal text, length, or its hash.
$password.Add_TextChanged({
    if ($password.Text -ceq 'qx9vz7km') {Write-FixtureEvent 'protected-match' 'protected' 'True'}
})
$plain.Add_TextChanged({
    if ($plain.Text -ceq 'abc') {Write-FixtureEvent 'ordinary-match' 'ordinary' 'True'}
    if ($plain.Text -ceq 'abcde') {Write-FixtureEvent 'ordinary-after-match' 'ordinary' 'True'}
})
$button.Add_Click({Write-FixtureEvent 'activation' 'submit' 'True'})
$form.Controls.AddRange(@($plain,$password,$button))
$form.Add_Shown({$form.Activate();[void]$plain.Focus();Write-FixtureEvent 'ready' 'ordinary'})
$timer=[Windows.Forms.Timer]::new()
$timer.Interval=120000
$timer.Add_Tick({$form.Close()})
$timer.Start()
[void]$form.ShowDialog()
