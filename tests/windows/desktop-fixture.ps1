Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[System.Windows.Forms.Application]::EnableVisualStyles()
$form = [Windows.Forms.Form]::new()
$form.Text = 'AllAloud CI Window'
$form.ClientSize = [Drawing.Size]::new(440,240)
$form.StartPosition = 'CenterScreen'
$first = [Windows.Forms.Button]::new()
$first.Text = 'Alpha action'
$first.Location = [Drawing.Point]::new(20,20)
$first.Size = [Drawing.Size]::new(180,32)
$first.TabIndex = 0
$second = [Windows.Forms.Button]::new()
$second.Text = 'Beta action'
$second.Location = [Drawing.Point]::new(20,65)
$second.Size = [Drawing.Size]::new(180,32)
$second.TabIndex = 1
$second.Add_Click({
    [void][Windows.Forms.MessageBox]::Show($form,'Gamma dialog content','Gamma dialog')
})
$edit = [Windows.Forms.TextBox]::new()
$edit.Location = [Drawing.Point]::new(20,110)
$edit.Size = [Drawing.Size]::new(360,32)
$edit.Text = 'Delta text'
$edit.AccessibleName = 'Delta editor'
$edit.TabIndex = 2
$form.Controls.AddRange(@($first,$second,$edit))
$form.Add_Shown({ $form.Activate(); [void]$first.Focus() })
$timer = [Windows.Forms.Timer]::new()
$timer.Interval = 120000
$timer.Add_Tick({ $form.Close() })
$timer.Start()
[void]$form.ShowDialog()
