# Hosted Windows only: interact with the fresh child process and its own game.
# Never enumerate the desktop, send global input, or inspect a different process.
param([Parameter(Mandatory=$true)][string]$Binary,[Parameter(Mandatory=$true)][string]$Out)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
public static class KatakageOwnedGame {
 delegate bool Callback(IntPtr window,IntPtr ignored);
 [DllImport("user32.dll")] static extern bool EnumThreadWindows(uint tid,Callback callback,IntPtr ignored);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr handle,out uint pid);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h,StringBuilder name,int n);
 [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
 public static IntPtr[] Find(Process own) {
   var handles=new HashSet<IntPtr>();int pid=own.Id;own.Refresh();
   foreach(ProcessThread thread in own.Threads) EnumThreadWindows((uint)thread.Id,delegate(IntPtr h,IntPtr x) {
     uint found;if(GetWindowThreadProcessId(h,out found)==0 || found!=pid || !IsWindowVisible(h))return true;
     var name=new StringBuilder(160);GetWindowText(h,name,name.Capacity);
     if(name.ToString()=="Tic-tac-toe | Katakage")handles.Add(h);
     return true;
   },IntPtr.Zero);
   var ids=new IntPtr[handles.Count];handles.CopyTo(ids);return ids;
 }
}
'@
$dir=[IO.Path]::GetFullPath($Out)
if(Test-Path (Join-Path $dir 'game-provider-ready.json')){throw 'Use a fresh output directory.'}
[IO.Directory]::CreateDirectory($dir)|Out-Null
$i=[Diagnostics.ProcessStartInfo]::new();$i.FileName=(Resolve-Path $Binary).Path
$i.Arguments='--native-game-provider "'+$dir+'"';$i.UseShellExecute=$false
$child=[Diagnostics.Process]::Start($i)
$runUntil=[DateTime]::UtcNow.AddSeconds(44)
$ct=[Windows.Automation.ControlType];$ae=[Windows.Automation.AutomationElement]
$scope=[Windows.Automation.TreeScope]::Descendants
function Read-Receipt([string]$name) {
 $path=Join-Path $dir $name
 while([DateTime]::UtcNow -lt $runUntil){
  if(Test-Path $path){
   $r=Get-Content $path -Raw|ConvertFrom-Json
   if([int]$r.pid -ne $child.Id){throw 'Receipt is not from the newly launched app.'}
   return $r
  }
  if($child.HasExited){break}
  Start-Sleep -Milliseconds 100
 }
 throw "The own-window fixture did not write $name."
}
function Find-OwnControl([string]$label,$role,[bool]$enabled) {
 $condition=[Windows.Automation.AndCondition]::new(
   [Windows.Automation.PropertyCondition]::new($ae::NameProperty,$label),
   [Windows.Automation.PropertyCondition]::new($ae::ControlTypeProperty,$role))
 while([DateTime]::UtcNow -lt $runUntil -and -not $child.HasExited){
  $windows=@([KatakageOwnedGame]::Find($child))
  if($windows.Count -eq 1){
   try {
    $h=$windows[0];$root=$ae::FromHandle($h)
    if($root.Current.ProcessId -eq $child.Id -and [IntPtr]$root.Current.NativeWindowHandle -eq $h -and $root.Current.Name -ceq 'Tic-tac-toe | Katakage'){
     $found=@($root.FindAll($scope,$condition)|Where-Object {$_.Current.ProcessId -eq $child.Id -and -not $_.Current.IsOffscreen})
     if($found.Count -eq 1 -and $found[0].Current.IsEnabled -eq $enabled){return $found[0]}
    }
   }catch [Windows.Automation.ElementNotAvailableException]{}
  }
  Start-Sleep -Milliseconds 100
 }
 throw "Missing unique visible own-window role for $label (enabled should be $enabled)."
}
function Invoke-Verified([string]$label){
 $node=Find-OwnControl $label $ct::Button $true
 $action=$null
 if(-not $node.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern,[ref]$action)){
  throw "The own accessible button $label has no InvokePattern."
 }
 $action.Invoke()
}
try {
 $ready=Read-Receipt 'game-provider-ready.json'
 if(-not $ready.empty -or -not $ready.native_window_visible -or $ready.address -cne 'katakage://tictactoe' -or $ready.title -cne 'Tic-tac-toe | Katakage'){
  throw 'Unexpected own-window game application receipt.'
 }
 $null=Find-OwnControl 'Your turn (X)' $ct::Text $true
 for($row=1;$row -le 3;$row++){for($column=1;$column -le 3;$column++){
  $null=Find-OwnControl ('Row '+$row+', column '+$column+': empty') $ct::Button $true
 }}
 Invoke-Verified 'Row 1, column 1: empty'
 $moved=Read-Receipt 'game-provider-moved.json'
 if(-not $moved.exact_square -or -not $moved.bot_replied_once){throw 'App did not independently verify the move.'}
 $null=Find-OwnControl 'Row 1, column 1: your X' $ct::Button $false
 Invoke-Verified 'New game'
 $done=Read-Receipt 'game-provider-receipt.json'
 if($done.status -cne 'passed' -or $done.address -cne 'katakage://tictactoe' -or -not $done.new_game_empty -or -not $done.turn_restored){throw 'App did not independently verify New game.'}
 if(-not $child.WaitForExit(6000) -or $child.ExitCode -ne 0){throw 'The game fixture did not exit successfully.'}
 Write-Output 'PASS Windows: nine visible own-window game buttons, exact square Invoke, occupied-cell disabled state, bot reply and real New game Invoke.'
}finally{
 if(-not $child.HasExited){$child.Kill();$child.WaitForExit(3000)|Out-Null}
 $child.Dispose()
}
