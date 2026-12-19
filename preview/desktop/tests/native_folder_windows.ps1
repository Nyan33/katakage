# Verify one native folder dialog belonging to a fresh child process in this test.
# Never inspect the desktop, send global input, or enumerate personal filenames.
param([Parameter(Mandatory=$true)][string]$Binary,[Parameter(Mandatory=$true)][string]$Out)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
public static class KatakageFolderDialog {
 delegate bool Callback(IntPtr window,IntPtr ignored);
 [DllImport("user32.dll")] static extern bool EnumThreadWindows(uint tid,Callback callback,IntPtr ignored);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr handle,out uint pid);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h,StringBuilder name,int n);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h,StringBuilder name,int n);
 [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent,Callback callback,IntPtr ignored);
 [DllImport("user32.dll")] static extern bool IsChild(IntPtr parent,IntPtr child);
 [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr h);
 [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr h);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeout(IntPtr h,uint msg,UIntPtr w,IntPtr p,uint flags,uint timeout,out UIntPtr result);
 [DllImport("user32.dll",EntryPoint="SendMessageTimeoutW",CharSet=CharSet.Unicode)] static extern IntPtr GetControlText(IntPtr h,uint msg,UIntPtr w,StringBuilder p,uint flags,uint timeout,out UIntPtr result);
 [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h,uint msg,UIntPtr w,IntPtr p);
 public sealed class ButtonProbe {
   public IntPtr Handle=IntPtr.Zero;
   public int NativeIdOk, NamedDefault, VisibleReady, DefaultId;
 }
 static bool IsOwnDialog(IntPtr dialog,int pid) {
   uint owner;if(dialog==IntPtr.Zero || GetWindowThreadProcessId(dialog,out owner)==0 || owner!=pid)return false;
   var type=new StringBuilder(160);GetClassName(dialog,type,type.Capacity);
   var title=new StringBuilder(160);GetWindowText(dialog,title,title.Capacity);
   return type.ToString()=="#32770" && title.ToString()=="Choose a local project folder";
 }
 public static ButtonProbe ConfirmButton(IntPtr dialog,int pid) {
   var probe=new ButtonProbe();
   if(!IsOwnDialog(dialog,pid))return probe;
   // DM_GETDEFID reports the control identifier, even if the native button
   // sits under a non-dialog layout host rather than directly under #32770.
   UIntPtr response;
   if(SendMessageTimeout(dialog,0x0400,UIntPtr.Zero,IntPtr.Zero,2,200,out response)!=IntPtr.Zero) {
    ulong result=response.ToUInt64();if(((result>>16)&0xffff)==0x534b)probe.DefaultId=(int)(result&0xffff);
   }
   var candidates=new HashSet<IntPtr>();
   EnumChildWindows(dialog,delegate(IntPtr h,IntPtr x) {
    uint owner;if(!IsChild(dialog,h) || GetWindowThreadProcessId(h,out owner)==0 || owner!=pid)return true;
    var type=new StringBuilder(80);GetClassName(h,type,type.Capacity);
    if(type.ToString()!="Button")return true;
    int id=GetDlgCtrlID(h);
    bool idOK=id==1, candidateDefault=id>2 && id==probe.DefaultId;
    if(idOK)probe.NativeIdOk++;
    if(!idOK && !candidateDefault)return true;
    var caption=new StringBuilder(80);
    UIntPtr textSize;
    GetControlText(h,0x000D,(UIntPtr)caption.Capacity,caption,2,200,out textSize);
    string text=caption.ToString().Replace("&","").Replace("_","").Trim();
    bool known=text.Equals("Select Folder",StringComparison.OrdinalIgnoreCase) || text.Equals("Choose Folder",StringComparison.OrdinalIgnoreCase) || text.Equals("Open",StringComparison.OrdinalIgnoreCase);
    if(candidateDefault && known)probe.NamedDefault++;
    if(!idOK && !known)return true;
    if(text.Equals("Cancel",StringComparison.OrdinalIgnoreCase) || !IsWindowVisible(h) || !IsWindowEnabled(h))return true;
    probe.VisibleReady++;candidates.Add(h);return true;
   },IntPtr.Zero);
   if(candidates.Count==1)foreach(IntPtr h in candidates)probe.Handle=h;
   return probe;
 }
 public static bool ClickVerified(IntPtr dialog,IntPtr button,int pid) {
   // Revalidate ownership, exact dialog title and one unique native button
   // immediately before dispatching only that Button's own standard click.
   if(button==IntPtr.Zero || ConfirmButton(dialog,pid).Handle!=button)return false;
   return PostMessage(button,0x00F5,UIntPtr.Zero,IntPtr.Zero); // BM_CLICK
 }
 public static IntPtr[] Find(Process own) {
   var list=new HashSet<IntPtr>();int pid=own.Id;own.Refresh();foreach(ProcessThread thread in own.Threads) EnumThreadWindows((uint)thread.Id,delegate(IntPtr h,IntPtr x){
    uint id;if(GetWindowThreadProcessId(h,out id)==0 || id!=pid)return true;
    var s=new StringBuilder(160);GetClassName(h,s,s.Capacity);if(s.ToString()!="#32770")return true;
    s.Clear();GetWindowText(h,s,s.Capacity);if(s.ToString()=="Choose a local project folder")list.Add(h);return true;
   },IntPtr.Zero);var handles=new IntPtr[list.Count];list.CopyTo(handles);return handles;
 }
}
'@
$dir=[IO.Path]::GetFullPath($Out)
if(Test-Path (Join-Path $dir 'folder-request.json')){throw 'Use a fresh output directory.'}
[IO.Directory]::CreateDirectory($dir)|Out-Null
$i=[Diagnostics.ProcessStartInfo]::new();$i.FileName=(Resolve-Path $Binary).Path
$i.Arguments='--native-folder-driver "'+$dir+'"';$i.UseShellExecute=$false
$child=[Diagnostics.Process]::Start($i)
try {
 $deadline=[DateTime]::UtcNow.AddSeconds(50);$selected=$false;$clicked=$false;$owned=$false;$rows=0;$buttons=0;$entered=$false;$inside=$false;$uiaKnown=0;$uiaReady=0;$nativeIdOk=0;$namedDefault=0;$nativeReady=0;$defaultId=0;$method="none"
 $ae=[Windows.Automation.AutomationElement];$ct=[Windows.Automation.ControlType];$scope=[Windows.Automation.TreeScope]::Descendants
 $walker=[Windows.Automation.TreeWalker]::ControlViewWalker
 function Get-UniqueFixtureItems($root,[string]$name){
  $cond=[Windows.Automation.PropertyCondition]::new($ae::NameProperty,$name)
  $items=[Collections.Generic.List[object]]::new()
  foreach($match in $root.FindAll($scope,$cond)){
   $item=$match
   for($n=0;$n -lt 4 -and $null -ne $item;$n++){
    if($item.Current.ProcessId -ne $child.Id -or [Windows.Automation.Automation]::Compare($root,$item)){break}
    if($item.Current.ControlType -in @($ct::ListItem,$ct::DataItem)){
     $p=$null
     if($item.Current.IsEnabled -and -not $item.Current.IsOffscreen -and $item.TryGetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern,[ref]$p)){
      $duplicate=$false;foreach($prior in $items){if([Windows.Automation.Automation]::Compare($prior,$item)){$duplicate=$true;break}}
      if(-not $duplicate){$items.Add($item)}
     };break
    };$item=$walker.GetParent($item)
   }
  }
  $items
 }

 while([DateTime]::UtcNow -lt $deadline -and -not $child.HasExited -and -not $clicked){
  Start-Sleep -Milliseconds 160
  $file=Join-Path $dir 'folder-request.json';if(-not (Test-Path $file)){continue}
  $req=Get-Content $file -Raw|ConvertFrom-Json
  if([int]$req.pid -ne $child.Id -or $req.fixture -cne 'Katakage chosen workspace' -or $req.title -cne 'Choose a local project folder'){throw 'Invalid own-process fixture request.'}
  $handles=@([KatakageFolderDialog]::Find($child));if($handles.Count -ne 1){continue}
  try{
   $h=$handles[0];$dialog=$ae::FromHandle($h)
   if($dialog.Current.ProcessId -ne $child.Id -or [IntPtr]$dialog.Current.NativeWindowHandle -ne $h -or $dialog.Current.Name -cne $req.title){continue}
   $owned=$true
   if($entered){
    # A fixture subfolder exists only in the desired directory. This makes
    # confirmation mean "use the directory currently shown" even on providers
    # where a highlighted child row does not populate the selection field.
    $inside=@(Get-UniqueFixtureItems $dialog 'Katakage directory sentinel').Count -eq 1
    if(-not $inside){continue}
   }else{
    $items=@(Get-UniqueFixtureItems $dialog ([string]$req.fixture))
    $rows=$items.Count;if($rows -ne 1){continue}
    $sel=$items[0].GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern)
    $sel.Select();$selected=$sel.Current.IsSelected;if(-not $selected){continue}
    $enter=$null
    if($items[0].TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern,[ref]$enter)){
     $enter.Invoke();$entered=$true;continue
    }
   }
   # Resolve the dialog's own standard button (not a localized caption or a
   # random default). Handle failure via explicitly recognized captions only.
   $native=[KatakageFolderDialog]::ConfirmButton($h,$child.Id)
   $confirm=$native.Handle
   $nativeIdOk=$native.NativeIdOk;$namedDefault=$native.NamedDefault;$nativeReady=$native.VisibleReady;$defaultId=$native.DefaultId
   $accepts=[Collections.Generic.List[object]]::new()
   if($confirm -ne [IntPtr]::Zero){
    $c=$ae::FromHandle($confirm)
    if($c.Current.ProcessId -eq $child.Id -and [IntPtr]$c.Current.NativeWindowHandle -eq $confirm -and $c.Current.ControlType -eq $ct::Button -and $c.Current.IsEnabled -and -not $c.Current.IsOffscreen){
     $p=$null;if($c.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern,[ref]$p)){$accepts.Add($c)}
    }
   }
   if($accepts.Count -eq 0){
    $controls=$dialog.FindAll($scope,[Windows.Automation.PropertyCondition]::new($ae::ControlTypeProperty,$ct::Button))
    $uiaKnown=0;$uiaReady=0
    foreach($c in $controls){
     if($c.Current.ProcessId -ne $child.Id){continue}
     $name=($c.Current.Name -replace '[&_]', '').Trim()
     $id=[string]$c.Current.AutomationId
     if($name -notin @('Select Folder','Choose Folder') -and -not ($name -eq 'Open' -and ($id -eq '1' -or ($defaultId -gt 2 -and $id -eq [string]$defaultId)))){continue}
     $uiaKnown++
     if(-not $c.Current.IsEnabled -or $c.Current.IsOffscreen){continue}
     $uiaReady++
     $p=$null;if($c.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern,[ref]$p)){$accepts.Add($c)}
    }
   }
   $buttons=$accepts.Count
   if(-not $inside -and -not $sel.Current.IsSelected){continue}
   if($buttons -eq 1){
    $accepts[0].GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke();$clicked=$true;$method='uia'
   }elseif($buttons -eq 0 -and $inside -and [KatakageFolderDialog]::ClickVerified($h,$confirm,$child.Id)){
    # The fixture directory is independently proven by the sentinel above.
    # This still requires the separate Rust receipt; a dispatched click is not a pass.
    $clicked=$true;$method='native-button'
   }
  }catch [Windows.Automation.ElementNotAvailableException]{}
 }
 if(-not $clicked){throw "No verified selection: own=$owned, exactRows=$rows, selected=$selected, entered=$entered, inside=$inside, confirmButtons=$buttons, nativeIdOk=$nativeIdOk, namedDefault=$namedDefault, defaultId=$defaultId, nativeReady=$nativeReady, uiaKnown=$uiaKnown, uiaReady=$uiaReady"}
 if(-not $child.WaitForExit(17000) -or $child.ExitCode -ne 0){
  $observation=Join-Path $dir 'folder-app-observation.json'
  if(Test-Path $observation){Write-Output ("Folder: "+(Get-Content $observation -Raw))}
  throw "The native app did not accept the selected folder (method=$method, inside=$inside, nativeIdOk=$nativeIdOk, nativeReady=$nativeReady, defaultId=$defaultId)."
 }
 $r=Get-Content (Join-Path $dir 'native-folder-receipt.json') -Raw|ConvertFrom-Json
 if([int]$r.pid -ne $child.Id -or $r.status -ne 'passed' -or -not $r.fresh_blank -or -not $r.previous_bookmark_absent -or -not $r.exact_document){throw 'Independent application verification is missing.'}
 Write-Output ('Verified folder control method: '+$method)
 Write-Output 'PASS Windows: selected one scoped project folder with the actual system dialog; a blank tab without the old bookmark opened, then the correct same-name document was rendered.'
} finally {if(-not $child.HasExited){$child.Kill();$child.WaitForExit(3000)|Out-Null};$child.Dispose()}
