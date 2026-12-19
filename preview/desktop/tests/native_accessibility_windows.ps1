# Verify provider semantics on the single native Katakage child created by this test.
param([Parameter(Mandatory=$true)][string]$Binary,[Parameter(Mandatory=$true)][string]$Out)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$dir=[IO.Path]::GetFullPath($Out)
if(Test-Path (Join-Path $dir 'tree-verified.json')){throw 'Use a fresh output directory.'}
[IO.Directory]::CreateDirectory($dir) | Out-Null
$i=[Diagnostics.ProcessStartInfo]::new()
$i.FileName=(Resolve-Path $Binary).Path;$i.Arguments='--native-a11y-driver "'+$dir+'"';$i.UseShellExecute=$false
$child=[Diagnostics.Process]::Start($i)
$nodes=New-Object 'System.Collections.Generic.List[Object]'
function Find-OwnedControl($Name,$Role) {
  $until=[DateTime]::UtcNow.AddSeconds(12)
  while([DateTime]::UtcNow -lt $until -and -not $child.HasExited) {
    $child.Refresh()
    if($child.MainWindowHandle -ne [IntPtr]::Zero) {
      try {
        $root=[Windows.Automation.AutomationElement]::FromHandle($child.MainWindowHandle)
        if($root.Current.ProcessId -eq $child.Id) {
          $nameCond=[Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty,$Name)
          $typeCond=[Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ControlTypeProperty,$Role)
          $found=$root.FindAll([Windows.Automation.TreeScope]::Descendants,[Windows.Automation.AndCondition]::new($nameCond,$typeCond))
          foreach($el in $found){if($el.Current.ProcessId -eq $child.Id -and -not $el.Current.IsOffscreen -and $el.Current.IsEnabled){
            $nodes.Add(@{name=$el.Current.Name;role=$el.Current.ControlType.ProgrammaticName})|Out-Null
            return $el
          }}
        }
      } catch [Windows.Automation.ElementNotAvailableException]{}
    }
    Start-Sleep -Milliseconds 160
  }
  throw "The own-window accessibility tree did not expose a visible enabled '$Name' with role '$Role'."
}
function Invoke-Owned($el){
  $pattern=$null
  if(-not $el.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern,[ref]$pattern)){throw "Control $($el.Current.Name) has no real InvokePattern."}
  $pattern.Invoke()
}
try{
  $button=[Windows.Automation.ControlType]::Button
  $edit=[Windows.Automation.ControlType]::Edit
  $null=Find-OwnedControl 'Open a local page' $edit
  Invoke-Owned (Find-OwnedControl 'Open new tab' $button)
  Invoke-Owned (Find-OwnedControl 'Menu' $button)
  Invoke-Owned (Find-OwnedControl 'New tab settings' $button)
  $null=Find-OwnedControl 'Close new tab settings' $button
  $proof=@{pid=$child.Id;provider='Windows UI Automation';controls=$nodes.ToArray()}|ConvertTo-Json -Depth 6
  [IO.File]::WriteAllText((Join-Path $dir 'tree-writing.json'),$proof)
  [IO.File]::Move((Join-Path $dir 'tree-writing.json'),(Join-Path $dir 'tree-verified.json'))
  if(-not $child.WaitForExit(16000) -or $child.ExitCode -ne 0){throw 'Native app failed to verify the changes from provider actions.'}
  $r=Get-Content (Join-Path $dir 'native-a11y-receipt.json') -Raw|ConvertFrom-Json
  if([int]$r.pid -ne $child.Id -or $r.status -ne 'passed'){throw 'Missing matching application receipt.'}
  Write-Output 'PASS Windows: native Edit/Button semantics and real provider-driven actions; not a screen reader or IME assessment.'
}finally{
  if(-not $child.HasExited){$child.Kill();$child.WaitForExit(3000)|Out-Null};$child.Dispose()
}
