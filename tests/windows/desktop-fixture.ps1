$ErrorActionPreference = 'Stop'
Write-Output "Fixture initializing: architecture=$([Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture) STA=$([Threading.Thread]::CurrentThread.GetApartmentState()) PID=$PID"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[System.Windows.Forms.Application]::EnableVisualStyles()
$form = [Windows.Forms.Form]::new()
$form.Text = 'AllAloud CI Window'
$form.ClientSize = [Drawing.Size]::new(520,460)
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
$check = [Windows.Forms.CheckBox]::new()
$check.Text = 'Epsilon checkbox'
$check.Location = [Drawing.Point]::new(20,155)
$check.Size = [Drawing.Size]::new(220,32)
$check.TabIndex = 3
$radio = [Windows.Forms.RadioButton]::new()
$radio.Text = 'Zeta radio'
$radio.Location = [Drawing.Point]::new(20,195)
$radio.Size = [Drawing.Size]::new(220,32)
$radio.TabIndex = 4
$radio.Checked = $true
$radio.TabStop = $true
$alternate = [Windows.Forms.RadioButton]::new()
$alternate.Text = 'Zeta alternate'
$alternate.Location = [Drawing.Point]::new(250,195)
$alternate.Size = [Drawing.Size]::new(220,32)
$alternate.TabIndex = 5
$alternate.TabStop = $false
$slider = [Windows.Forms.TrackBar]::new()
$slider.AccessibleName = 'Eta slider'
$slider.Location = [Drawing.Point]::new(20,235)
$slider.TabIndex = 6
$doc = [Windows.Forms.TextBox]::new()
$doc.Multiline = $true
$doc.AccessibleName = 'Theta document'
$doc.Text = 'First synthetic line.' + [Environment]::NewLine + 'Second synthetic line.'
$doc.Location = [Drawing.Point]::new(20,295)
$doc.Size = [Drawing.Size]::new(460,110)
$doc.TabIndex = 7
$form.Controls.AddRange(@($first,$second,$edit,$check,$radio,$alternate,$slider,$doc))
$form.Add_Shown({ $form.Activate(); [void]$first.Focus(); Write-Output "Fixture shown: handle=$($form.Handle)" | Out-Host })
$timer = [Windows.Forms.Timer]::new()
$timer.Interval = 240000
$timer.Add_Tick({ $form.Close() })
$timer.Start()
[void]$form.ShowDialog()
