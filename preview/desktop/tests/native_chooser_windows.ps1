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
  $seenDialog=$false;$matchedTitle=$false;$sawEdit=$false;$sawOpen=$false
  function Save-Diagnostic([string]$stage) {
    $proof=@{stage=$stage;request=(Test-Path $requestFile);pending=(Test-Path (Join-Path $dir 'chooser-requested-and-pending.json'));returned=(Test-Path (Join-Path $dir 'chooser-returned-to-application.json'));ownedDialog=$seenDialog;expectedTitle=$matchedTitle;filenameControl=$sawEdit;openControl=$sawOpen;invoked=$clicked;childExited=$child.HasExited}
    [IO.File]::WriteAllText((Join-Path $dir 'native-chooser-diagnostic.json'),($proof|ConvertTo-Json -Compress))
    Write-Output ("Chooser: "+($proof|ConvertTo-Json -Compress))
  }
  function Find-FilenameEdit($dialog,$scope,$ids) {
    # Common Item Dialog versions differ: the named FileNameControlHost can hold
    # a distinct editable child even when the legacy numeric combo id is absent.
    $role=[Windows.Automation.AutomationElement]::ControlTypeProperty
    $edit=[Windows.Automation.ControlType]::Edit
    foreach($name in @('FileNameControlHost','1148','1152')) {
      $hostElement=$dialog.FindFirst($scope,[Windows.Automation.PropertyCondition]::new($ids,$name))
      if($null -eq $hostElement -or $hostElement.Current.ProcessId -ne $child.Id){continue}
      if($hostElement.Current.ControlType -eq $edit){return $hostElement}
      $edits=$hostElement.FindAll($scope,[Windows.Automation.PropertyCondition]::new($role,$edit))
      foreach($el in $edits){if($el.Current.ProcessId -eq $child.Id -and $el.Current.IsEnabled -and -not $el.Current.IsOffscreen){return $el}}
      $pv=$null
      if($hostElement.TryGetCurrentPattern([Windows.Automation.ValuePattern]::Pattern,[ref]$pv) -and -not $pv.Current.IsReadOnly){return $hostElement}
    }
    return $null
  }
  while([DateTime]::UtcNow -lt $until -and -not $child.HasExited -and -not $clicked) {
    Start-Sleep -Milliseconds 180
    if(-not(Test-Path $requestFile)){continue}
    $r=Get-Content $requestFile -Raw | ConvertFrom-Json
    if([int]$r.pid -ne $child.Id){throw 'Receipt is not from the launched process.'}
    if([IO.Path]::GetFileName([string]$r.filename) -ne 'Native chooser sample.html'){throw 'The app requested an unexpected test fixture.'}
    foreach($h in [KatakageOwnedDialog]::Get($child)) {
      $seenDialog=$true
      try {
        $dlg=[Windows.Automation.AutomationElement]::FromHandle($h)
        if($dlg.Current.ProcessId -ne $child.Id -or $dlg.Current.Name -ne $r.dialog_title){continue}
        $matchedTitle=$true
        $scope=[Windows.Automation.TreeScope]::Descendants
        $ids=[Windows.Automation.AutomationElement]::AutomationIdProperty
        $text=Find-FilenameEdit $dlg $scope $ids
        $open=$dlg.FindFirst($scope,[Windows.Automation.PropertyCondition]::new($ids,'1'))
        if($null -ne $text){$sawEdit=$true}
        if($null -ne $open -and $open.Current.ProcessId -eq $child.Id){$sawOpen=$true}
        if($null -eq $text -or $null -eq $open -or $open.Current.ProcessId -ne $child.Id){continue}
        $value=$null
        if(-not $text.TryGetCurrentPattern([Windows.Automation.ValuePattern]::Pattern,[ref]$value) -or $value.Current.IsReadOnly){continue}
        $press=$null
        if(-not $open.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern,[ref]$press)){continue}
        $value.SetValue([string]$r.filename);$press.Invoke();$clicked=$true;break
      }catch [Windows.Automation.ElementNotAvailableException]{continue}
    }
  }
  if(-not $clicked){Save-Diagnostic 'dialog-not-driven';throw 'The fixture modal was not driven. See the sanitized chooser diagnostic for the failing stage.'}
  if(-not $child.WaitForExit(20000) -or $child.ExitCode -ne 0){Save-Diagnostic 'app-did-not-accept';throw 'The native app did not accept the selected document.'}
  $receipt=Get-Content (Join-Path $dir 'native-chooser-receipt.json') -Raw | ConvertFrom-Json
  if($receipt.status -ne 'passed' -or [int]$receipt.pid -ne $child.Id -or -not(Test-Path (Join-Path $dir 'native-chosen.png'))){throw 'Missing verified app-side result.'}
  Save-Diagnostic 'verified'
  Write-Output 'PASS Windows: selected an owned local fixture through the real file dialog and verified the app result.'
}finally{
  if(-not $child.HasExited){$child.Kill();$child.WaitForExit(3000)|Out-Null}
  $child.Dispose()
}
