# Native UIA choices in one known test window. No global input or unrelated controls.
param([Parameter(Mandatory=$true)][string]$Binary,[Parameter(Mandatory=$true)][string]$Out)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$d=[IO.Path]::GetFullPath($Out)
if(Test-Path (Join-Path $d 'choice-actions-done.json')){throw 'Use a fresh directory.'}
[IO.Directory]::CreateDirectory($d)|Out-Null
$i=[Diagnostics.ProcessStartInfo]::new()
$i.FileName=(Resolve-Path $Binary).Path;$i.Arguments='--native-choice-provider "'+$d+'"';$i.UseShellExecute=$false
$child=[Diagnostics.Process]::Start($i)
function Known-Choice([string]$Name,$Role) {
  $until=[DateTime]::UtcNow.AddSeconds(12)
  $ae=[Windows.Automation.AutomationElement]
  $diag=@{actualWindow=$false;titleByOS=$false;titleByProvider=$false;modelReady=$false;nameHits=0;roleHits=0;visibleUnique=0}
  while([DateTime]::UtcNow -lt $until -and -not $child.HasExited){
    Start-Sleep -Milliseconds 110;$child.Refresh()
    $ready=Join-Path $d 'presentation.json'
    if(-not (Test-Path $ready)){continue}
    $r=Get-Content $ready -Raw|ConvertFrom-Json
    if([int]$r.pid -ne $child.Id -or $r.model_ready -ne $true -or $r.locked_checked -ne $true -or $r.locked_disabled -ne $true){throw 'Wrong or incomplete fixture presentation receipt.'}
    $diag.modelReady=$true
    if($child.MainWindowHandle -eq [IntPtr]::Zero){continue}
    try {
      $root=$ae::FromHandle($child.MainWindowHandle)
      if($root.Current.ProcessId -ne $child.Id -or [IntPtr]$root.Current.NativeWindowHandle -ne $child.MainWindowHandle){continue}
      $diag.actualWindow=$true
      $t='Katakage private choice receipt | Katakage'
      $diag.titleByProvider=$root.Current.Name -ceq $t
      $diag.titleByOS=$child.MainWindowTitle -ceq $t
      # PID, HWND and the private disposable fixture receipt are all required.
      # Either provider's root label or the actual OS title must also agree.
      if(-not $diag.titleByProvider -and -not $diag.titleByOS){continue}
      $n=[Windows.Automation.PropertyCondition]::new($ae::NameProperty,$Name)
      $named=$root.FindAll([Windows.Automation.TreeScope]::Descendants,$n)
      $diag.nameHits=$named.Count;$diag.roleHits=0
      $candidates=[Collections.Generic.List[object]]::new()
      foreach($el in $named){
        if($el.Current.ProcessId -ne $child.Id -or $el.Current.ControlType -ne $Role){continue}
        $diag.roleHits++
        if($el.Current.IsOffscreen){continue}
        $dupe=$false;foreach($prior in $candidates){if([Windows.Automation.Automation]::Compare($prior,$el)){$dupe=$true;break}}
        if(-not $dupe){$candidates.Add($el)}
      }
      $diag.visibleUnique=$candidates.Count
      if($candidates.Count -eq 1){return $candidates[0]}
    }catch [Windows.Automation.ElementNotAvailableException]{}
  }
  throw ("Missing expected own-window role for "+$Name+": "+($diag|ConvertTo-Json -Compress))
}
try{
  $check=[Windows.Automation.ControlType]::CheckBox;$button=[Windows.Automation.ControlType]::Button
  $toggle=[Windows.Automation.TogglePattern]::Pattern
  $locked=Known-Choice 'Locked fixture' $check
  if($locked.Current.IsEnabled -or $locked.GetCurrentPattern($toggle).Current.ToggleState -ne [Windows.Automation.ToggleState]::On){throw 'Wrong disabled checkbox state.'}
  $pin=Known-Choice 'Pin fixture' $check
  $p=$pin.GetCurrentPattern($toggle)
  if($p.Current.ToggleState -ne [Windows.Automation.ToggleState]::Off){throw 'Wrong initial checkbox state.'}
  $p.Toggle()
  $changed=$false
  for($k=0;$k -lt 12 -and -not $changed;$k++){
    Start-Sleep -Milliseconds 120
    try{$again=Known-Choice 'Pin fixture' $check;$changed=$again.GetCurrentPattern($toggle).Current.ToggleState -eq [Windows.Automation.ToggleState]::On}catch [Windows.Automation.ElementNotAvailableException]{}
  }
  if(-not $changed){throw 'The checkbox did not toggle through UI Automation.'}
  $roomy=Known-Choice 'Roomy fixture' $button;$roomy.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
  Start-Sleep -Milliseconds 200
  $tmp=Join-Path $d 'choice-writing.json'
  [IO.File]::WriteAllText($tmp,(@{pid=$child.Id}|ConvertTo-Json -Compress))
  [IO.File]::Move($tmp,(Join-Path $d 'choice-actions-done.json'))
  if(-not $child.WaitForExit(16000) -or $child.ExitCode -ne 0){throw 'App did not independently verify UIA actions.'}
  $r=Get-Content (Join-Path $d 'native-choice-receipt.json') -Raw|ConvertFrom-Json
  if([int]$r.pid -ne $child.Id -or $r.status -ne 'passed'){throw 'Missing verified native choice receipt.'}
  Write-Output 'PASS Windows UIA: checkbox Toggle, disabled state, radio-option button Invoke and engine group state. Not a physical screen reader or IME assessment.'
}finally{
  if(-not $child.HasExited){$child.Kill();$child.WaitForExit(3000)|Out-Null};$child.Dispose()
}
