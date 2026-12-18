# Verify only the standard common dialog belonging to the Katakage child launched here.
# No global SendKeys, desktop capture, unrelated windows, registry edits or installs.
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
public static class KatakageOwnedDialog {
  private delegate bool EnumWindow(IntPtr window, IntPtr param);
  [DllImport("user32.dll")] private static extern bool EnumThreadWindows(uint tid, EnumWindow callback, IntPtr param);
  [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll",CharSet=CharSet.Unicode)] private static extern int GetClassName(IntPtr h,StringBuilder name,int n);
  public static IntPtr[] Get(Process process) {
    var list=new List<IntPtr>();int child=process.Id;process.Refresh();
    foreach(ProcessThread thread in process.Threads) EnumThreadWindows((uint)thread.Id,delegate(IntPtr h,IntPtr p) {
      uint owner;GetWindowThreadProcessId(h,out owner);if(owner!=child)return true;
      var name=new StringBuilder(128);GetClassName(h,name,128);if(name.ToString()=="#32770")list.Add(h);
      return true;
    },IntPtr.Zero);
    return list.ToArray();
  }
}
'@
$dir=[IO.Path]::GetFullPath($Out)
if(Test-Path (Join-Path $dir 'request.json')){throw 'Use a fresh output directory for this test.'}
[IO.Directory]::CreateDirectory($dir) | Out-Null
$info=[Diagnostics.ProcessStartInfo]::new()
$info.FileName=(Resolve-Path $Binary).Path
$info.Arguments='--native-chooser-driver "'+$dir+'"'
$info.UseShellExecute=$false
$child=[Diagnostics.Process]::Start($info)
try {
  $until=[DateTime]::UtcNow.AddSeconds(50)
  $requestFile=Join-Path $dir 'request.json'
  $clicked=$false
  while([DateTime]::UtcNow -lt $until -and -not $child.HasExited -and -not $clicked) {
    Start-Sleep -Milliseconds 180
    if(-not(Test-Path $requestFile)){continue}
    $r=Get-Content $requestFile -Raw | ConvertFrom-Json
    if([int]$r.pid -ne $child.Id){throw 'Receipt is not from the launched process.'}
    foreach($h in [KatakageOwnedDialog]::Get($child)) {
      try {
        $dlg=[Windows.Automation.AutomationElement]::FromHandle($h)
        if($dlg.Current.ProcessId -ne $child.Id -or $dlg.Current.Name -ne $r.dialog_title){continue}
        $scope=[Windows.Automation.TreeScope]::Descendants
        $ids=[Windows.Automation.AutomationElement]::AutomationIdProperty
        $nameBox=$dlg.FindFirst($scope,[Windows.Automation.PropertyCondition]::new($ids,'1148'))
        $open=$dlg.FindFirst($scope,[Windows.Automation.PropertyCondition]::new($ids,'1'))
        if($null -eq $nameBox -or $null -eq $open){continue}
        $text=$nameBox
        $value=$null
        if(-not $text.TryGetCurrentPattern([Windows.Automation.ValuePattern]::Pattern,[ref]$value)) {
          $text=$nameBox.FindFirst($scope,[Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ControlTypeProperty,[Windows.Automation.ControlType]::Edit))
          if($null -eq $text -or -not $text.TryGetCurrentPattern([Windows.Automation.ValuePattern]::Pattern,[ref]$value)){continue}
        }
        $press=$null
        if(-not $open.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern,[ref]$press)){continue}
        $value.SetValue([string]$r.filename);$press.Invoke();$clicked=$true;break
      }catch [Windows.Automation.ElementNotAvailableException]{continue}
    }
  }
  if(-not $clicked){throw 'No matching real file dialog and filename/open controls were available in the launched process.'}
  if(-not $child.WaitForExit(20000) -or $child.ExitCode -ne 0){throw 'The native app did not accept the selected document.'}
  $receipt=Get-Content (Join-Path $dir 'native-chooser-receipt.json') -Raw | ConvertFrom-Json
  if($receipt.status -ne 'passed' -or [int]$receipt.pid -ne $child.Id -or -not(Test-Path (Join-Path $dir 'native-chosen.png'))){throw 'Missing verified app-side result.'}
  Write-Output 'PASS Windows: selected an owned local fixture through the real file dialog and verified the app result.'
}finally{
  if(-not $child.HasExited){$child.Kill();$child.WaitForExit(3000)|Out-Null}
  $child.Dispose()
}
