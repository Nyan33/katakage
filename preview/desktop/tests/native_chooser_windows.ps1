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
  [DllImport("user32.dll")] private static extern bool IsChild(IntPtr parent,IntPtr child);
  [DllImport("user32.dll")] private static extern IntPtr GetParent(IntPtr h);
  [DllImport("user32.dll")] private static extern int GetDlgCtrlID(IntPtr h);
  // Only for descendants of this exact verified common dialog in our own test process.
  public static bool IsFileField(IntPtr dlg,IntPtr input,int pid) {
    if(input==IntPtr.Zero || !IsChild(dlg,input))return false;
    bool field=false;IntPtr h=input;
    for(int i=0;i<16 && h!=IntPtr.Zero && h!=dlg;i++,h=GetParent(h)) {
      uint owner;GetWindowThreadProcessId(h,out owner);if(owner!=pid)return false;
      int id=GetDlgCtrlID(h); if(id==1148 || id==1152)field=true;
      if(field && GetParent(h)==dlg)return true;
    }
    return field && h==dlg;
  }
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
  $script:chooserCandidates=[Collections.Generic.HashSet[string]]::new()
  function Save-Diagnostic([string]$stage) {
    $proof=@{stage=$stage;request=(Test-Path $requestFile);pending=(Test-Path (Join-Path $dir 'chooser-requested-and-pending.json'));returned=(Test-Path (Join-Path $dir 'chooser-returned-to-application.json'));ownedDialog=$seenDialog;expectedTitle=$matchedTitle;filenameControl=$sawEdit;openControl=$sawOpen;invoked=$clicked;childExited=$child.HasExited;candidateKinds=@($script:chooserCandidates|Sort-Object)}
    [IO.File]::WriteAllText((Join-Path $dir 'native-chooser-diagnostic.json'),($proof|ConvertTo-Json -Compress))
    Write-Output ("Chooser: "+($proof|ConvertTo-Json -Compress))
  }
  function Test-FileLabel([string]$name) {
    if([string]::IsNullOrWhiteSpace($name)){return $false}
    # This CI is en-US; common translations are safe exact values for other runners.
    $label=($name -replace '[&_:\uFF1A]','').Trim().ToLowerInvariant()
    return $label -in @('file name','filename','nom du fichier','dateiname','nombre de archivo',(-join [char[]]@(0x0438,0x043C,0x044F,0x0020,0x0444,0x0430,0x0439,0x043B,0x0430)),(-join [char[]]@(0x30D5,0x30A1,0x30A4,0x30EB,0x540D)))
  }
  function Find-FilenameEdit($dialog,[IntPtr]$handle,$scope,$ids) {
    $ae=[Windows.Automation.AutomationElement]
    $role=$ae::ControlTypeProperty
    $edit=[Windows.Automation.ControlType]::Edit
    $combo=[Windows.Automation.ControlType]::ComboBox
    $cond=[Windows.Automation.OrCondition]::new(
      [Windows.Automation.PropertyCondition]::new($role,$edit),
      [Windows.Automation.PropertyCondition]::new($role,$combo))
    $edits=[Collections.Generic.List[object]]::new()
    $combos=[Collections.Generic.List[object]]::new()
    $unlabelled=[Collections.Generic.List[object]]::new()
    # Accept at most one otherwise unidentified visible *Edit* in the exact
    # fixture dialog. Never consider a search/address bar, or a foreign child.
    $allowSingle=$dialog.Current.ProcessId -eq $child.Id -and $dialog.Current.Name -ceq 'Open HTML in this workspace' -and [IntPtr]$dialog.Current.NativeWindowHandle -eq $handle
    foreach($el in $dialog.FindAll($scope,$cond)){
      if($el.Current.ProcessId -ne $child.Id -or -not $el.Current.IsEnabled){continue}
      $isEdit=$el.Current.ControlType -eq $edit
      $tag=if($isEdit){'edit'}else{'combo'}
      $pv=$null
      $writable=$el.TryGetCurrentPattern([Windows.Automation.ValuePattern]::Pattern,[ref]$pv) -and -not $pv.Current.IsReadOnly
      $linked=$false;$known=$false;$negative=$false
      $walker=[Windows.Automation.TreeWalker]::RawViewWalker;$cur=$el
      # Exact name, LabeledBy or well-known common-dialog control ID on this
      # candidate or its containing *file field*, never merely a sibling.
      for($depth=0;$depth -lt 6 -and $null -ne $cur;$depth++){
        if([Windows.Automation.Automation]::Compare($cur,$dialog) -or $cur.Current.ProcessId -ne $child.Id){break}
        if($cur.Current.ControlType -eq [Windows.Automation.ControlType]::ToolBar){$negative=$true;break}
        $id=[string]$cur.Current.AutomationId;$name=[string]$cur.Current.Name
        if($id -match '(?i)search|addressband' -or $name -match '^(?i:search)(?: |$)'){$negative=$true;break}
        if($id -in @('FileNameControlHost','1148','1152')){$known=$true}
        if(Test-FileLabel $name){$linked=$true}
        $label=$cur.Current.LabeledBy
        if($null -ne $label -and $label.Current.ProcessId -eq $child.Id -and (Test-FileLabel $label.Current.Name)){$linked=$true}
        $cur=$walker.GetParent($cur)
      }
      $hwnd=[IntPtr]$el.Current.NativeWindowHandle
      if([KatakageOwnedDialog]::IsFileField($handle,$hwnd,$child.Id)){$known=$true}
      # Diagnostics deliberately contain no control captions, typed text, file paths,
      # unknown automation IDs or unrelated window data.
      [void]$script:chooserCandidates.Add(("$tag known=$known label=$linked writable=$writable excluded=$negative"))
      if($negative -or -not $writable){continue}
      if(-not $known -and -not $linked){
        if($allowSingle -and $isEdit -and -not $el.Current.IsOffscreen){$unlabelled.Add($el)}
        continue
      }
      if($isEdit){$edits.Add($el)}else{$combos.Add($el)}
    }
    if($edits.Count -eq 1){return $edits[0]}
    if($edits.Count -eq 0 -and $combos.Count -eq 1){return $combos[0]}
    if($allowSingle -and $edits.Count -eq 0 -and $combos.Count -eq 0 -and $unlabelled.Count -eq 1){
      [void]$script:chooserCandidates.Add('selected only visible writable non-address edit')
      return $unlabelled[0]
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
        $text=Find-FilenameEdit $dlg $h $scope $ids
        $open=$dlg.FindFirst($scope,[Windows.Automation.PropertyCondition]::new($ids,'1'))
        if($null -ne $text){$sawEdit=$true}
        if($null -ne $open -and $open.Current.ProcessId -eq $child.Id){$sawOpen=$true}
        if($null -eq $text -or $null -eq $open -or $open.Current.ProcessId -ne $child.Id){continue}
        $value=$null
        if(-not $text.TryGetCurrentPattern([Windows.Automation.ValuePattern]::Pattern,[ref]$value) -or $value.Current.IsReadOnly){continue}
        $press=$null
        if(-not $open.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern,[ref]$press)){continue}
        $value.SetValue([string]$r.filename)
        if([string]$value.Current.Value -cne [string]$r.filename){throw 'Owned filename field did not accept the entire fixture path.'}
        $press.Invoke();$clicked=$true;break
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
