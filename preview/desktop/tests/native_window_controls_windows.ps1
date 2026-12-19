# Windows CI only. No desktop enumeration, global input, or access to other windows.
param([Parameter(Mandatory=$true)][string]$Binary,[Parameter(Mandatory=$true)][string]$Out)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class OwnCaption {
 [StructLayout(LayoutKind.Sequential)] public struct Rect {public int X,Y,R,B;}
 [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
 [DllImport("user32.dll",EntryPoint="GetWindowLongW")] static extern int GetWindowLong(IntPtr h,int idx);
 public static bool HasSystemCaption(IntPtr h){return (GetWindowLong(h,-16)&0x00c00000)==0x00c00000;}

 [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
 [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h,out Rect r);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h,out uint p);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h,StringBuilder s,int n);
 [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h,int cmd);
 public static bool Owned(IntPtr h,int expected){if(h==IntPtr.Zero||!IsWindow(h))return false;
 uint pid;GetWindowThreadProcessId(h,out pid);var s=new StringBuilder(160);GetWindowText(h,s,160);
 return pid==(uint)expected&&s.ToString()=="Window controls fixture | Katakage";}
 public static int[] Bounds(IntPtr h){ Rect r;if(!GetWindowRect(h,out r))return new int[0];return new int[]{r.X,r.Y,r.R-r.X,r.B-r.Y};}
}
'@
$dir=[IO.Path]::GetFullPath($Out);[void][IO.Directory]::CreateDirectory($dir)
if([IO.Directory]::EnumerateFileSystemEntries($dir).GetEnumerator().MoveNext()){throw 'Use a fresh native controls folder.'}
$info=[Diagnostics.ProcessStartInfo]::new();$info.FileName=(Resolve-Path $Binary).Path
$info.Arguments='--native-window-controls-driver "'+$dir+'"';$info.UseShellExecute=$false
$child=[Diagnostics.Process]::Start($info)
function Wait-For([scriptblock]$test,[string]$message){
 $until=[DateTime]::UtcNow.AddSeconds(9);do{if(& $test){return};Start-Sleep -Milliseconds 80}while([DateTime]::UtcNow -lt $until);throw $message
}
function Require-Owner{if(-not [OwnCaption]::Owned($script:handle,$child.Id)){throw 'The handle no longer belongs to the exact fixture.'}}
function Invoke-Button([string]$name){
 Wait-For {
  try {
   Require-Owner;$root=[Windows.Automation.AutomationElement]::FromHandle($script:handle)
   if($root.Current.ProcessId -ne $child.Id -or $root.Current.Name -cne 'Window controls fixture | Katakage'){return $false}
   $condition=[Windows.Automation.AndCondition]::new([Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ControlTypeProperty,[Windows.Automation.ControlType]::Button),[Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty,$name))
   $matches=@($root.FindAll([Windows.Automation.TreeScope]::Descendants,$condition)|Where-Object {$_.Current.ProcessId -eq $child.Id -and -not $_.Current.IsOffscreen -and $_.Current.IsEnabled})
   if($matches.Count -ne 1){return $false};$invoke=$null
   if(-not $matches[0].TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern,[ref]$invoke)){return $false}
   $invoke.Invoke();return $true
  }catch [Windows.Automation.ElementNotAvailableException]{return $false}
 } ("No unique actionable own-window button: "+$name)
}
try{
 Wait-For {Test-Path -LiteralPath (Join-Path $dir 'ready.json')} 'Own browser did not report an undecorated native window.'
 $ready=Get-Content (Join-Path $dir 'ready.json') -Raw|ConvertFrom-Json
 if([int]$ready.pid -ne $child.Id -or -not $ready.undecorated){throw 'Wrong window receipt.'}
 $child.Refresh();$script:handle=$child.MainWindowHandle;Require-Owner
 $normal=[OwnCaption]::Bounds($script:handle)
 if([OwnCaption]::HasSystemCaption($script:handle)){throw 'Windows still has the system title-bar style.'}
 if([OwnCaption]::IsZoomed($script:handle) -or [OwnCaption]::IsIconic($script:handle)){throw 'Unexpected initial state.'}
 Invoke-Button 'Maximize window';Wait-For {Require-Owner;[OwnCaption]::IsZoomed($script:handle)} 'Maximize did not reach Windows.'
 $large=[OwnCaption]::Bounds($script:handle)
 if($large[2] -le $normal[2] -and $large[3] -le $normal[3]){throw 'Maximize did not enlarge the native surface.'}
 Invoke-Button 'Restore window';Wait-For {Require-Owner;$r=[OwnCaption]::Bounds($script:handle);(-not [OwnCaption]::IsZoomed($script:handle) -and [Math]::Abs($r[2]-$normal[2]) -le 3 -and [Math]::Abs($r[3]-$normal[3]) -le 3)} 'Restore did not restore original dimensions.'
 Invoke-Button 'Minimize window';Wait-For {Require-Owner;[OwnCaption]::IsIconic($script:handle)} 'Minimize did not reach Windows.'
 Require-Owner;[void][OwnCaption]::ShowWindowAsync($script:handle,9)
 Wait-For {Require-Owner;-not [OwnCaption]::IsIconic($script:handle)} 'Own minimized fixture could not be restored.'
 Invoke-Button 'Close window'
 if(-not $child.WaitForExit(7000) -or $child.ExitCode -ne 0){throw 'Native close did not exit the fixture normally.'}
 $closed=Get-Content (Join-Path $dir 'closed.json') -Raw|ConvertFrom-Json
 if([int]$closed.pid -ne $child.Id -or -not $closed.closed -or -not $closed.saved){throw 'App did not run its regular close and save path.'}
 Write-Output 'PASS Windows: one undecorated native fixture, accessible controls, OS-confirmed maximize, restore, minimize and ordinary close/save. No global input.'
}finally{if(-not $child.HasExited){$child.Kill();$child.WaitForExit(3000)|Out-Null};$child.Dispose()}
