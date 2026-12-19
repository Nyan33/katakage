# Verify provider semantics on the single native Katakage child created by this test.
param([Parameter(Mandatory=$true)][string]$Binary,[Parameter(Mandatory=$true)][string]$Out)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$dir=[IO.Path]::GetFullPath($Out)
if(Test-Path (Join-Path $dir 'native-field-receipt.json')){throw 'Use a fresh output directory.'}
[IO.Directory]::CreateDirectory($dir) | Out-Null
$i=[Diagnostics.ProcessStartInfo]::new()
$i.FileName=(Resolve-Path $Binary).Path;$i.Arguments='--native-field-driver "'+$dir+'"';$i.UseShellExecute=$false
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
function Edit-OwnedAddress([string]$text){
  $e=Find-OwnedControl 'Open a local page' ([Windows.Automation.ControlType]::Edit)
  $v=$null
  if(-not $e.TryGetCurrentPattern([Windows.Automation.ValuePattern]::Pattern,[ref]$v) -or $v.Current.IsReadOnly){throw 'Address has no writable ValuePattern.'}
  $v.SetValue($text)
  $until=[DateTime]::UtcNow.AddSeconds(7)
  while([DateTime]::UtcNow -lt $until -and -not $child.HasExited){
    if($v.Current.Value -ceq $text){return}
    Start-Sleep -Milliseconds 80
  }
  throw 'The provider could not read back the expected draft.'
}
try{
  $draft='Caf'+[char]0x00E9+' '+[char]0x56F3+[char]0x66F8+[char]0x9928
  Edit-OwnedAddress $draft
  $until=[DateTime]::UtcNow.AddSeconds(8)
  while(-not (Test-Path (Join-Path $dir 'draft.json')) -and [DateTime]::UtcNow -lt $until -and -not $child.HasExited){Start-Sleep -Milliseconds 100}
  if(-not (Test-Path (Join-Path $dir 'draft.json'))){throw 'App did not observe the unsubmitted non-ASCII draft.'}
  $probe=Get-Content (Join-Path $dir 'draft.json') -Raw|ConvertFrom-Json
  if([int]$probe.pid -ne $child.Id -or $probe.draft -ne $true){throw 'Draft receipt mismatch.'}
  Edit-OwnedAddress 'study'
  Invoke-Owned (Find-OwnedControl 'Study, study.html' ([Windows.Automation.ControlType]::Button))
  if(-not $child.WaitForExit(14000) -or $child.ExitCode -ne 0){throw 'App did not confirm opening the selected fixture.'}
  $r=Get-Content (Join-Path $dir 'native-field-receipt.json') -Raw|ConvertFrom-Json
  if([int]$r.pid -ne $child.Id -or $r.status -ne 'passed'){throw 'Final native editing receipt mismatch.'}
  Write-Output 'PASS writable native address provider, Unicode readback and opening the chosen local suggestion. Not a physical keyboard or IME test.'
}finally{
  if(-not $child.HasExited){$child.Kill();$child.WaitForExit(3000)|Out-Null};$child.Dispose()
}
