# Hosted synthetic native Settings Center screenshot and geometry qualification.
# No reader, global input, speech, personal desktop capture or real profiles.
param(
 [Parameter(Mandatory)][string]$Executable,
 [Parameter(Mandatory)][string]$ReceiptPath,
 [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{40}$')][string]$ExpectedSource,
 [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedUiSha256,
 [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedTestSha256,
 [Parameter(Mandatory)][ValidateSet('arm64','x64')][string]$Architecture,
 [Parameter(Mandatory)][string]$GuiFixture,
 [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedFixtureSha256,
 [Parameter(Mandatory)][string]$ScreenshotPath,
 [Parameter(Mandatory)][switch]$AuthorizedDiagnostic
)
$ErrorActionPreference='Stop'
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted') { throw 'Screenshot capture restricted to isolated hosted synthetic CI' }
if (Test-Path -LiteralPath $ScreenshotPath) { throw 'New screenshot path required' }
if ((Get-FileHash -LiteralPath $GuiFixture -Algorithm SHA256).Hash -ne $ExpectedFixtureSha256) { throw 'Synthetic production model digest mismatch' }
if ((Get-Item -LiteralPath $GuiFixture).Length -gt 262144) { throw 'Synthetic model exceeds bound' }
$fixture=Get-Content -Raw -LiteralPath $GuiFixture | ConvertFrom-Json
if ($fixture.show.type -cne 'dialog_show' -or $fixture.pane.type -cne 'dialog_pane' -or $fixture.focus.type -cne 'dialog_focus' -or $fixture.show.dialog.id -ne $fixture.pane.id -or $fixture.show.dialog.id -ne $fixture.focus.id -or $fixture.focus.control -cnotin @('tree','results')) { throw 'Unexpected synthetic settings model' }
Add-Type -AssemblyName System.Drawing
if (-not ('AllAloudGui' -as [type])) {
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class AllAloudGui {
 [StructLayout(LayoutKind.Sequential)] public struct Rect { public int L,T,R,B; }
 [StructLayout(LayoutKind.Sequential)] public struct Point { public int X,Y; }
 [StructLayout(LayoutKind.Sequential)] struct GuiThread {
   public int Size, Flags; public IntPtr Active,Focus,Capture,MenuOwner,MoveSize,Caret; public Rect CaretRect;
 }
 public class Child {
   public long Hwnd {get;set;} public int Id {get;set;} public string Class {get;set;}
   public int L {get;set;} public int T {get;set;} public int R {get;set;} public int B {get;set;}
   public bool Group {get;set;} public bool Enabled {get;set;}
 }
 delegate bool EnumProc(IntPtr hwnd,IntPtr data);
 [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
 [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h,out Rect r);
 [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h,out Rect r);
 [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h,ref Point p);
 [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
 [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr h,EnumProc callback,IntPtr data);
 [DllImport("user32.dll")] static extern IntPtr GetParent(IntPtr h);
 [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr h);
 [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr h);
 [DllImport("user32.dll")] static extern int GetWindowLongW(IntPtr h,int index);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h,StringBuilder name,int n);
 [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint thread,ref GuiThread info);
 [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(Point p);
 [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h,uint flags);
 [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h,int attr,out Rect r,int size);
 public static string ClassName(IntPtr h) { var name=new StringBuilder(256); if(GetClassNameW(h,name,name.Capacity)==0) throw new Exception("class query failed"); return name.ToString(); }
 public static Rect Frame(IntPtr h) { Rect r; if(DwmGetWindowAttribute(h,9,out r,16)!=0) throw new Exception("actual frame query failed"); return r; }
 public static long Focus(IntPtr root) { uint pid; uint thread=GetWindowThreadProcessId(root,out pid); var g=new GuiThread(); g.Size=Marshal.SizeOf(typeof(GuiThread)); if(!GetGUIThreadInfo(thread,ref g)) throw new Exception("GUI thread query failed"); return g.Focus.ToInt64(); }
 public static Rect Client(IntPtr parent) {
   Rect r; if(!GetClientRect(parent,out r)) throw new Exception("client query failed"); var p=new Point(); if(!ClientToScreen(parent,ref p)) throw new Exception("client origin failed"); r.L+=p.X;r.R+=p.X;r.T+=p.Y;r.B+=p.Y;return r;
 }
 public static Child[] Children(IntPtr parent) {
   var result=new List<Child>(); bool valid=true;
   EnumChildWindows(parent,delegate(IntPtr h,IntPtr unused) {
     if(GetParent(h)!=parent || !IsWindowVisible(h)) return true;
     Rect r; if(!GetWindowRect(h,out r)) {valid=false;return false;}
     string c; try {c=ClassName(h);} catch {valid=false;return false;}
     result.Add(new Child{Hwnd=h.ToInt64(),Id=GetDlgCtrlID(h),Class=c,L=r.L,T=r.T,R=r.R,B=r.B,Group=c=="Button"&&(GetWindowLongW(h,-16)&15)==7,Enabled=IsWindowEnabled(h)});
     return true;
   },IntPtr.Zero);
   if(!valid) throw new Exception("child geometry unavailable");
   return result.ToArray();
 }
 public static string[] Problems(IntPtr parent,Child[] children) {
   var result=new List<string>(); Rect r=Client(parent);
   foreach(var c in children) if(c.L<r.L || c.T<r.T || c.R>r.R || c.B>r.B || c.R<=c.L || c.B<=c.T) result.Add("clipped or empty child "+c.Id+" "+c.Class);
   for(int i=0;i<children.Length;i++) for(int j=i+1;j<children.Length;j++) {
     var a=children[i];var b=children[j];
     bool overlap=a.L<b.R&&b.L<a.R&&a.T<b.B&&b.T<a.B;
     bool contained=(a.Group&&a.L<=b.L&&a.T<=b.T&&a.R>=b.R&&a.B>=b.B)||(b.Group&&b.L<=a.L&&b.T<=a.T&&b.R>=a.R&&b.B>=a.B);
     if(overlap&&!contained) result.Add("overlap "+a.Id+" "+a.Class+" / "+b.Id+" "+b.Class);
   }
   return result.ToArray();
 }
}
'@
}

if (!$AuthorizedDiagnostic) { throw 'Explicit exact helper diagnostic slot required' }
if (![Environment]::UserInteractive -or [Diagnostics.Process]::GetCurrentProcess().SessionId -eq 0) { throw 'Interactive native helper session required' }
if ($PSVersionTable.PSEdition -eq 'Desktop') {
 $osArchitecture=[System.Runtime.InteropServices.RuntimeInformation, mscorlib]::OSArchitecture.ToString()
 $processArchitecture=[System.Runtime.InteropServices.RuntimeInformation, mscorlib]::ProcessArchitecture.ToString()
} else {
 $osArchitecture=[System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
 $processArchitecture=[System.Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture.ToString()
}
if ($osArchitecture.ToLowerInvariant() -ne $Architecture -or $processArchitecture.ToLowerInvariant() -ne $Architecture) { throw 'Exact native helper architecture required' }
if (Test-Path -LiteralPath $ReceiptPath) { throw 'New diagnostic receipt required' }
$exe=(Resolve-Path -LiteralPath $Executable).Path
if ([IO.Path]::GetFileName($exe) -cne 'okur-ui.exe' -or ((Get-Item -LiteralPath $exe).Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Original ordinary UI helper required' }
if ((Get-FileHash -Algorithm SHA256 -LiteralPath $exe).Hash -ne $ExpectedUiSha256 -or (Get-FileHash -Algorithm SHA256 -LiteralPath $PSCommandPath).Hash -ne $ExpectedTestSha256) { throw 'Original helper/test digest mismatch' }
$pe=[IO.File]::OpenRead($exe)
$binary=[IO.BinaryReader]::new($pe)
try {
 if ($binary.ReadUInt16() -ne 0x5a4d) { throw 'UI MZ header missing' }
 $pe.Position=0x3c
 $offset=$binary.ReadUInt32()
 if ($offset -gt $pe.Length-6) { throw 'UI PE offset invalid' }
 $pe.Position=$offset
 $machine=if ($Architecture -eq 'arm64') {0xaa64} else {0x8664}
 if ($binary.ReadUInt32() -ne 0x4550 -or $binary.ReadUInt16() -ne $machine) { throw 'UI PE architecture mismatch' }
} finally { $binary.Dispose() }

# Query the actual retained creation handle, not the loader's module
# enumeration (MainModule can be unavailable during early initialization).
# Compile before creating the helper; do not spend its lifetime loading
# the interop implementation. No PID reopen or fallback identity.
if (-not ('AllAloud.PrivateHelperImageV1' -as [type])) {
 Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
namespace AllAloud {
 public static class PrivateHelperImageV1 {
  [DllImport("kernel32.dll", CharSet=CharSet.Unicode, ExactSpelling=true, SetLastError=true)]
  [return:MarshalAs(UnmanagedType.Bool)]
  public static extern bool QueryFullProcessImageNameW(IntPtr process, uint flags, StringBuilder path, ref uint length);
 }
}
'@
}
function Confirm-OriginalHelperImage([IntPtr]$Handle,[string]$ExpectedPath) {
 if ($Handle -eq [IntPtr]::Zero) { throw 'Original helper handle absent' }
 $path=[Text.StringBuilder]::new(32768)
 [uint32]$length=$path.Capacity
 if (![AllAloud.PrivateHelperImageV1]::QueryFullProcessImageNameW($Handle,0,$path,[ref]$length)) {
  $code=[Runtime.InteropServices.Marshal]::GetLastWin32Error()
  throw ('Original retained helper image query failed: Win32 '+$code)
 }
 if ($length -eq 0 -or $length -ge $path.Capacity -or $path.ToString() -ine $ExpectedPath) {
  throw 'Original retained helper image mismatch'
 }
}
$info=[Diagnostics.ProcessStartInfo]::new()
$info.FileName=$exe
$info.UseShellExecute=$false
$info.RedirectStandardInput=$true
$info.RedirectStandardOutput=$true
$info.RedirectStandardError=$true
if ($PSVersionTable.PSEdition -ne 'Desktop') { $info.StandardInputEncoding=[Text.UTF8Encoding]::new($false) }
$info.StandardOutputEncoding=[Text.UTF8Encoding]::new($false)
$info.StandardErrorEncoding=[Text.UTF8Encoding]::new($false)
$helper=[Diagnostics.Process]::Start($info)
$stderr=$null
$previousDpi=[IntPtr]::Zero
$record=[ordered]@{source=$ExpectedSource;architecture=$Architecture;ui_executable_sha256=$ExpectedUiSha256;test_sha256=$ExpectedTestSha256;session=[Diagnostics.Process]::GetCurrentProcess().SessionId;ps_version=$PSVersionTable.PSVersion.ToString();creation_utc=$helper.StartTime.ToUniversalTime().ToString('o');classification='actual hosted native synthetic SettingsTree layout screenshot; no reader, physical keyboard or acoustic claim';fixture_sha256=$ExpectedFixtureSha256;gui_pass=$false;pid=$helper.Id;shown=$false;clean_exit=$false;stdout_eof=$false;stderr_eof=$false;forced=$false;exit_code=$null}
try {
 $stderr=$helper.StandardError.ReadToEndAsync()
 # Only the test caller's thread context, no global resolution/scale change.
 $previousDpi=[AllAloudGui]::SetThreadDpiAwarenessContext([IntPtr](-4))
 if($previousDpi -eq [IntPtr]::Zero){throw 'Per-monitor DPI-aware capture coordinates unavailable'}
 $record.identity_check='original-handle-unverified'
 $originalHandle=$helper.Handle
 if ($helper.HasExited) { throw 'Original helper exited before identity verification' }
 if ($originalHandle -eq [IntPtr]::Zero) { throw 'Original helper handle absent' }
 if ($helper.SessionId -ne $record.session) { throw 'Original helper session mismatch' }
 $record.identity_check='original-session-verified'
 Confirm-OriginalHelperImage $originalHandle $exe
 if ($helper.HasExited -or $helper.Handle -ne $originalHandle -or $helper.StartTime.ToUniversalTime().ToString('o') -cne $record.creation_utc) { throw 'Original helper identity changed before protocol release' }
 $record.identity_check='retained-original-handle-image-verified'
 if ($helper.StandardInput.Encoding.GetPreamble().Length -ne 0) { throw 'Unexpected original helper input preamble; no dialog released' }
 function Send-FixedDialog([string]$Message) {
  if ($Message -match '[^\x20-\x7e]') { throw 'Only fixed ASCII dialog protocol permitted' }
  $bytes=[Text.Encoding]::ASCII.GetBytes($Message+[char]10)
  $helper.StandardInput.BaseStream.Write($bytes,0,$bytes.Length)
  $helper.StandardInput.BaseStream.Flush()
 }

 $id=[int]$fixture.show.dialog.id
 Send-FixedDialog ($fixture.show | ConvertTo-Json -Depth 30 -Compress -EscapeHandling EscapeNonAscii)
 $clock=[Diagnostics.Stopwatch]::StartNew()
 $limit=10000
 for ($count=0; $count -lt 16; $count++) {
  $line=$helper.StandardOutput.ReadLineAsync()
  if (!$line.Wait([Math]::Max(0,$limit-[int]$clock.ElapsedMilliseconds)) -or $null -eq $line.Result) { throw 'Original native DialogShown missing' }
  $message=$line.Result | ConvertFrom-Json
  if ($message.type -ceq 'dialog_shown' -and $message.id -eq $id) {
   if ($helper.HasExited) { throw 'Original native dialog helper exited prematurely' }
   $record.shown=$true
   break
  }
  if ($message.type -cne 'dialog_changed' -or $message.id -ne $id) { throw 'Unexpected original native dialog event' }
 }
 if (!$record.shown) { throw 'Original native DialogShown not established' }

 Send-FixedDialog ($fixture.pane | ConvertTo-Json -Depth 30 -Compress -EscapeHandling EscapeNonAscii)
 $currentPage=$fixture.pane.page
 foreach($update in $fixture.transition){
  if($update.id -ne $id -or $update.type -cnotin @('dialog_set','dialog_items','dialog_label','dialog_swap','dialog_pane')){throw 'Unexpected synthetic GUI transition'}
  if($update.type -ceq 'dialog_pane'){
   if($update.page.id -ne $id -or @($update.page.controls).Count -gt 128){throw 'Unexpected synthetic pane replacement'}
   $currentPage=$update.page
  }
  Send-FixedDialog ($update | ConvertTo-Json -Depth 30 -Compress -EscapeHandling EscapeNonAscii)
 }
 Send-FixedDialog ($fixture.focus | ConvertTo-Json -Depth 30 -Compress -EscapeHandling EscapeNonAscii)
 $focusClass=if($fixture.focus.control -ceq 'results'){'ListBox'}else{'SysTreeView32'}
 $deadline=[Diagnostics.Stopwatch]::StartNew()
 $root=[IntPtr]::Zero
 $ready=$false
 while ($deadline.ElapsedMilliseconds -lt 4000) {
  $root=[AllAloudGui]::GetForegroundWindow()
  [uint32]$owner=0
  [void][AllAloudGui]::GetWindowThreadProcessId($root,[ref]$owner)
  if (!$helper.HasExited -and $owner -eq $helper.Id -and [AllAloudGui]::ClassName($root) -ceq '#32770') {
   $children=@([AllAloudGui]::Children($root))
   $panes=@($children | Where-Object Class -CEQ '#32770')
   $tree=@($children | Where-Object Class -EQ $focusClass)
   if ($panes.Count -eq 1 -and $tree.Count -eq 1 -and [AllAloudGui]::Focus($root) -eq $tree[0].Hwnd) {
    $ready=$true; break
   }
  }
  Start-Sleep -Milliseconds 50
 }
 if (!$ready) { throw 'Actual Settings Center pane and original tree focus not established' }
 Start-Sleep -Milliseconds 150
 if([AllAloudGui]::GetForegroundWindow() -ne $root -or $helper.HasExited){throw 'Native dialog lost foreground before capture'}
 $children=@([AllAloudGui]::Children($root))
 $panes=@($children | Where-Object Class -CEQ '#32770')
 if($panes.Count -ne 1){throw 'Original pane changed before capture'}
 $pane=[IntPtr]$panes[0].Hwnd
 $paneChildren=@([AllAloudGui]::Children($pane))
 $record.dpi=[AllAloudGui]::GetDpiForWindow($root)
 $record.root_children=$children
 $record.pane_children=$paneChildren
 $record.requested_focus_verified=$true
 $record.focus_control=$fixture.focus.control
 $record.geometry_problems=@([AllAloudGui]::Problems($root,$children))+@([AllAloudGui]::Problems($pane,$paneChildren))
 foreach ($idName in @('apply','ok','cancel','application','description','search',$fixture.focus.control)) {
  $index=-1
  for ($i=0;$i -lt $fixture.show.dialog.controls.Count;$i++) {if($fixture.show.dialog.controls[$i].id -ceq $idName){$index=$i;break}}
  if($index -lt 0){throw 'Synthetic required control absent'}
  $nativeId=if($idName -ceq 'ok'){1}elseif($idName -ceq 'cancel'){2}else{100+$index}
  if(@($children | Where-Object Id -EQ $nativeId).Count -ne 1){$record.geometry_problems+=('missing original control '+$idName)}
 }
 for ($i=0;$i -lt $currentPage.controls.Count;$i++) {
  if (@($paneChildren | Where-Object Id -EQ (100+$i)).Count -ne 1) {$record.geometry_problems+=('missing pane control index '+$i)}
 }
 # Capture the actual screen pixels of the owned foreground window only.
 # A headed synthetic runner is mandatory; no PrintWindow/mock fallback.
 $frame=[AllAloudGui]::Frame($root)
 $record.frame=$frame
 $width=$frame.R-$frame.L;$height=$frame.B-$frame.T
 if($width -le 0 -or $height -le 0 -or $width -gt 4096 -or $height -gt 4096 -or $record.dpi -eq 0){throw 'Invalid native screenshot geometry'}
 $client=[AllAloudGui]::Client($root)
 foreach($xy in @(@(($client.L+2),($client.T+2)),@(($client.R-3),($client.T+2)),@(($client.L+2),($client.B-3)),@(($client.R-3),($client.B-3)))){
  $point=[AllAloudGui+Point]::new();$point.X=$xy[0];$point.Y=$xy[1]
  if([AllAloudGui]::GetAncestor([AllAloudGui]::WindowFromPoint($point),2) -ne $root){throw 'Original native window is clipped or occluded'}
 }
 if([AllAloudGui]::GetForegroundWindow() -ne $root -or $helper.HasExited -or $helper.Handle -ne $originalHandle){throw 'Original native foreground identity lost before capture'}
 $bitmap=[Drawing.Bitmap]::new($width,$height)
 $graphics=[Drawing.Graphics]::FromImage($bitmap)
 try {
  $graphics.CopyFromScreen($frame.L,$frame.T,0,0,$bitmap.Size)
  if([AllAloudGui]::GetForegroundWindow() -ne $root -or $helper.HasExited){throw 'Original foreground lost during screenshot'}
  # Reject blank captures, not merely file creation.
  $colors=[Collections.Generic.HashSet[int]]::new()
  for($y=0;$y -lt $height;$y+=8){for($x=0;$x -lt $width;$x+=8){[void]$colors.Add($bitmap.GetPixel($x,$y).ToArgb())}}
  if($colors.Count -lt 8){throw 'Native screenshot blank or insufficient color variation'}
  $bitmap.Save($ScreenshotPath,[Drawing.Imaging.ImageFormat]::Png)
 } finally {$graphics.Dispose();$bitmap.Dispose()}
 $record.screenshot_sha256=(Get-FileHash -LiteralPath $ScreenshotPath -Algorithm SHA256).Hash
 $record.gui_pass=($record.geometry_problems.Count -eq 0)
 Send-FixedDialog ('{"type":"dialog_close","id":'+$id+'}')
 $helper.StandardInput.Close()
 $stdout=$helper.StandardOutput.ReadToEndAsync()
 if (!$helper.WaitForExit(10000)) { throw 'Original native helper close deadline' }
 $record.exit_code=$helper.ExitCode
 $record.stdout_eof=$stdout.Wait(2000)
 $record.stderr_eof=$stderr.Wait(2000)
 if ($record.exit_code -ne 0 -or !$record.stdout_eof -or !$record.stderr_eof) { throw 'Original native helper exit/pipe closure missing' }
 $record.clean_exit=$true
} catch {
 $record.failure_reason=$_.Exception.Message
 throw
} finally {
 try {
  if (!$helper.HasExited) {
   # No successful receipt on this path, even if closing the original
   # pipe lets an unshown helper exit normally.
   $record.original_window_present_at_failure=($helper.MainWindowHandle -ne [IntPtr]::Zero)
   try { $helper.StandardInput.Close() } catch {}
   if (!$helper.WaitForExit(2000)) {
    $record.forced=$true
    $helper.Kill()
    $record.forced_exit_observed=$helper.WaitForExit(2000)
   }
  }
  if ($helper.HasExited) { $record.observed_exit_code=$helper.ExitCode }
  if ($null -ne $stderr -and $stderr.Wait(2000)) {
   # Only this fixed synthetic helper's diagnostics, never general desktop data.
   $record.helper_diagnostic=$stderr.Result.Substring(0,[Math]::Min(4096,$stderr.Result.Length))
  }
 } finally {
  $helper.Dispose()
  if($previousDpi -ne [IntPtr]::Zero){[void][AllAloudGui]::SetThreadDpiAwarenessContext($previousDpi)}
  $record | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $ReceiptPath -Encoding utf8
 }
}
if ($record.identity_check -cne 'retained-original-handle-image-verified' -or !$record.shown -or !$record.clean_exit -or $record.forced -or !$record.gui_pass) { throw 'Native Settings Center visual or protocol qualification incomplete; retain diagnostic artifacts' }
