$ErrorActionPreference = 'Continue'
$control = 'C:\Fcitx5\bin\fcitx5-control.exe'
$data = "$env:LOCALAPPDATA\Fcitx5"
New-Item -ItemType Directory -Force $data | Out-Null
Copy-Item C:\Users\diaguser\AppData\Local\Fcitx5\packages, C:\Users\diaguser\AppData\Local\Fcitx5\repository $data -Recurse -Force
"installed: $((& $control --packages-list | ConvertFrom-Json).packages | Where-Object state -eq 'installed' | ForEach-Object id)"
Start-Process C:\Fcitx5\bin\fcitx5-launcher.exe -ArgumentList '--background'
Start-Sleep 8
Get-Process fcitx5* | ForEach-Object { "proc $($_.Name) $($_.Path)" }
"pipes: $((Get-ChildItem \\.\pipe\ | Where-Object Name -match 'itx' | ForEach-Object Name) -join ' ; ')"
$built = (Resolve-Path target/x86_64-pc-windows-msvc/release/fcitx5-control.exe).Path
Get-ChildItem C:\Fcitx5 -Recurse -Filter fcitx5-control.exe | ForEach-Object { Copy-Item $built $_.FullName -Force }
"status (fixed control): $(& $control --status)"
"status0: $(& $control --status)"
"diagnostics: $(& $control --diagnostics-plan 2>&1 | Select-Object -First 5)"
Get-ChildItem $data -Recurse -File | ForEach-Object { "file $($_.FullName) $($_.Length)" } | Where-Object { $_ -notmatch '\\packages\\versions' } | Select-Object -First 40
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms, System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Mouse {
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, IntPtr e);
  public static void Click(int x, int y) { SetCursorPos(x, y); System.Threading.Thread.Sleep(80); mouse_event(2,0,0,0,IntPtr.Zero); mouse_event(4,0,0,0,IntPtr.Zero); }
}
'@
$UIA = [System.Windows.Automation.AutomationElement]
function Shot([string] $name) {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $bmp.Save("C:\ev\$name.png"); $g.Dispose(); $bmp.Dispose()
}
function Window {
  $w = $null
  foreach ($proc in Get-Process fcitx5-config -ErrorAction SilentlyContinue) {
    $w = $UIA::RootElement.FindFirst([System.Windows.Automation.TreeScope]::Children,
      (New-Object System.Windows.Automation.PropertyCondition $UIA::ProcessIdProperty, $proc.Id))
    if ($w) { break }
  }
  $w
}
function Nodes {
  $list = @()
  $walker = [System.Windows.Automation.TreeWalker]::RawViewWalker
  foreach ($proc in Get-Process fcitx5-config -ErrorAction SilentlyContinue) {
    $wins = $UIA::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children,
      (New-Object System.Windows.Automation.PropertyCondition $UIA::ProcessIdProperty, $proc.Id))
    foreach ($w in $wins) {
      $child = $walker.GetFirstChild($w)
      while ($child) { $list += $child; $child = $walker.GetNextSibling($child) }
    }
  }
  $list
}
function Find([string] $name, [string] $type = '', [int] $index = 0) {
  $m = @(Nodes | Where-Object { $_.Current.Name -eq $name -and (-not $type -or $_.Current.ControlType.ProgrammaticName -eq "ControlType.$type") })
  if ($m.Count -gt $index) { $m[$index] } else { $null }
}
function ClickAt($el, [int] $dx = 0) {
  $r = $el.Current.BoundingRectangle
  [Mouse]::Click([int]($r.X + $r.Width / 2) + $dx, [int]($r.Y + $r.Height / 2)); Start-Sleep 1.5
}
function Invoke-Named([string] $name, [int] $index = 0) {
  $b = Find $name 'Button' $index
  if (-not $b) { "!! no button '$name' #$index"; return }
  $b.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke(); "invoked '$name' #$index"; Start-Sleep 2
}
function Step([string] $name) {
  "===== $name"
  Nodes | ForEach-Object { $c = $_.Current; "[$($c.ControlType.ProgrammaticName -replace 'ControlType.','')] '$($c.Name)' $($c.BoundingRectangle)" } |
    Where-Object { $_ -notmatch "'(Fcitx5|·|✎|◐|▤|◈|⚙|Appearance|Add-ons & Extensions|Advanced|Shortcuts|Startup)'" } |
    Select-Object -First 45
  "config: $((Get-Content "$data\config.toml" -Raw -ErrorAction SilentlyContinue) -replace "`r?`n", ' | ')"
  & $control --status | ConvertFrom-Json -ErrorAction SilentlyContinue |
    ForEach-Object { "status: im=$($_.current_input_method_id) launcher=$($_.launcher_reachable) engine=$($_.engine_state)" }
  Shot $name
}
Start-Process C:\Fcitx5\bin\fcitx5-config.exe
Start-Sleep 8
Step '01-open'
function RowNames { @(Nodes | Where-Object { $_.Current.ControlType.ProgrammaticName -eq 'ControlType.Text' -and $_.Current.Name -cmatch '^[a-z][a-z0-9-]*$' } | ForEach-Object { $_.Current.Name }) }
"rows before: $(RowNames)"
$found = $false
for ($attempt = 0; $attempt -lt 12 -and -not $found; $attempt++) {
  $add = Find 'Add' 'Button'
  ClickAt $add -110
  for ($i = 0; $i -lt $attempt; $i++) { [System.Windows.Forms.SendKeys]::SendWait('{DOWN}'); Start-Sleep -Milliseconds 300 }
  [System.Windows.Forms.SendKeys]::SendWait('{ENTER}'); Start-Sleep 1
  $before = RowNames
  Invoke-Named 'Add' | Out-Null
  $after = RowNames
  $new = @($after | Where-Object { $before -notcontains $_ })
  "attempt $attempt added: $new"
  if ($new -contains 'hangul') { $found = $true; break }
  if ($new.Count -eq 1) {
    $index = [array]::IndexOf($after, $new[0])
    Invoke-Named 'Remove' $index | Out-Null
  }
}
Step '04-hangul-added'
Invoke-Named 'Make default' 0
Step '05-make-default'
Invoke-Named 'Move up' 1
Step '06-move-up'
