$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[Windows.Forms.Application]::EnableVisualStyles()
$form = [Windows.Forms.Form]::new()
$form.Text = 'AllAloud Advanced CI'
$form.ClientSize = [Drawing.Size]::new(640,620)
$form.StartPosition = 'CenterScreen'
$menu = [Windows.Forms.MenuStrip]::new()
$file = [Windows.Forms.ToolStripMenuItem]::new('&File')
$open = [Windows.Forms.ToolStripMenuItem]::new('&Open synthetic')
$nested = [Windows.Forms.ToolStripMenuItem]::new('&Nested')
$leaf = [Windows.Forms.ToolStripMenuItem]::new('&Leaf command')
[void]$nested.DropDownItems.Add($leaf)
[void]$file.DropDownItems.Add($open)
[void]$file.DropDownItems.Add($nested)
[void]$menu.Items.Add($file)
$form.MainMenuStrip = $menu
$edit = [Windows.Forms.TextBox]::new()
$edit.AccessibleName = 'Sapphire editor'
$edit.Text = 'Xq Bravo Cedar'
$edit.Location = [Drawing.Point]::new(20,40)
$edit.Size = [Drawing.Size]::new(570,30)
$edit.TabIndex = 0
$document = [Windows.Forms.TextBox]::new()
$document.AccessibleName = 'Lapis multiline'
$document.Multiline = $true
$document.Text = 'First synthetic sentence.' + [Environment]::NewLine + 'Second synthetic sentence.'
$document.Location = [Drawing.Point]::new(20,80)
$document.Size = [Drawing.Size]::new(570,90)
$document.TabIndex = 1
$list = [Windows.Forms.ListBox]::new()
$list.AccessibleName = 'Planet list'
[void]$list.Items.Add('Mercury item')
[void]$list.Items.Add('Venus item')
$list.SelectedIndex = 0
$list.Location = [Drawing.Point]::new(20,185)
$list.Size = [Drawing.Size]::new(570,90)
$list.TabIndex = 2
$tree = [Windows.Forms.TreeView]::new()
$tree.AccessibleName = 'Planet tree'
$root = $tree.Nodes.Add('Saturn root')
[void]$root.Nodes.Add('Titan child')
$tree.SelectedNode = $root
$tree.Location = [Drawing.Point]::new(20,285)
$tree.Size = [Drawing.Size]::new(570,100)
$tree.TabIndex = 3
$grid = [Windows.Forms.DataGridView]::new()
$grid.AccessibleName = 'Planet grid'
$grid.AllowUserToAddRows = $false
$grid.ReadOnly = $true
[void]$grid.Columns.Add('planet','Planet')
[void]$grid.Columns.Add('moons','Moons')
[void]$grid.Rows.Add('Neptune','16')
[void]$grid.Rows.Add('Mars','2')
$grid.Location = [Drawing.Point]::new(20,400)
$grid.Size = [Drawing.Size]::new(570,160)
$grid.TabIndex = 4
$form.Controls.AddRange(@($edit,$document,$list,$tree,$grid,$menu))
$form.Add_Shown({
    $form.Activate()
    [void]$edit.Focus()
    $edit.SelectionStart = 0
    $edit.SelectionLength = 0
    Write-Output "Advanced fixture shown: architecture=$([Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture) PID=$PID handle=$($form.Handle)" | Out-Host
})
$timer = [Windows.Forms.Timer]::new()
$timer.Interval = 240000
$timer.Add_Tick({ $form.Close() })
$timer.Start()
[void]$form.ShowDialog()
