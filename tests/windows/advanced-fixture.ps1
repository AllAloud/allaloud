param([string]$Journal='')
. (Join-Path $PSScriptRoot 'fixture-journal.ps1')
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
$form.KeyPreview = $true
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
$edit.Add_TextChanged({ Write-FixtureEvent 'text' 'Sapphire editor' $edit.Text })
$edit.Add_GotFocus({ Write-FixtureEvent 'focus' 'Sapphire editor' })
$document.Add_GotFocus({ Write-FixtureEvent 'focus' 'Lapis multiline' })
$list.Add_GotFocus({ Write-FixtureEvent 'focus' 'Planet list' })
$tree.Add_AfterSelect({ param($sender,$event) Write-FixtureEvent 'tree-selection' 'Planet tree' $event.Node.Text })
$tree.Add_AfterExpand({ param($sender,$event) Write-FixtureEvent 'tree-expand' 'Planet tree' $event.Node.Text })
$tree.Add_GotFocus({ Write-FixtureEvent 'focus' 'Planet tree' })
$grid.Add_GotFocus({ Write-FixtureEvent 'focus' 'Planet grid' })
# Independent starting points for scenarios; the real OS focus event is still required.
$form.Add_KeyDown({
    param($sender,$event)
    $target = switch ($event.KeyCode) {
        'F2' { $edit }; 'F3' { $document }; 'F5' { $list }; 'F6' { $tree }; 'F7' { $grid }
    }
    if ($target) { [void]$target.Focus(); $event.SuppressKeyPress = $true }
})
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
