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

 [StructLayout(LayoutKind.Sequential)] struct Pt {public int X,Y;}
 [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr h,ref Pt p);
 [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr h);
 [DllImport("user32.dll")] static extern int GetSystemMetricsForDpi(int nIndex,uint dpi);
 [DllImport("user32.dll",CharSet=CharSet.Unicode,SetLastError=true)] static extern IntPtr SendMessageTimeout(IntPtr h,uint msg,UIntPtr wp,IntPtr lp,uint flags,uint timeout,out UIntPtr result);
 // Winit 0.30 intentionally keeps WS_CAPTION so the OS remains in charge of
 // minimize/maximize; its WM_NCCALCSIZE removes the standard title bar. Verify
 // the physical caption cost and a point in the actual top chrome, not that bit.
 public static bool HasSingleClientTitleStrip(IntPtr h,out int top,out int caption,out int hit){
   top=-1;caption=-1;hit=-1;Rect rect;Pt client=new Pt();uint dpi=GetDpiForWindow(h);
   if(dpi==0||!GetWindowRect(h,out rect)||!ClientToScreen(h,ref client))return false;
   top=client.Y-rect.Y;caption=GetSystemMetricsForDpi(4,dpi);
   Pt sample=new Pt(){X=(int)(125*dpi/96),Y=(int)(12*dpi/96)};
   if(!ClientToScreen(h,ref sample))return false;UIntPtr result;int xy=(sample.X&65535)|(sample.Y<<16);
   if(SendMessageTimeout(h,0x84,UIntPtr.Zero,(IntPtr)xy,2,1000,out result)==IntPtr.Zero)return false;
   hit=(int)result.ToUInt64();return top>=0 && top<caption && hit==1;
 }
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
 $top=0;$caption=0;$hit=0
 if(-not [OwnCaption]::HasSingleClientTitleStrip($script:handle,[ref]$top,[ref]$caption,[ref]$hit)){throw "Native caption overlap: top=$top nominalCaption=$caption hitTest=$hit"}
 Write-Output "Confirmed one title strip: non-client top=$top, normal caption=$caption, actual hit=$hit (HTCLIENT)."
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
