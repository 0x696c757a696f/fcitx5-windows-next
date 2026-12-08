$ErrorActionPreference = 'Continue'
New-Item -ItemType Directory -Force C:\ev | Out-Null
"interactive=$([Environment]::UserInteractive) session=$((Get-Process -Id $PID).SessionId)"
gh release download v0.1.5 -R $env:GITHUB_REPOSITORY -p 'fcitx5-windows-0.1.5-setup.exe' -D $env:RUNNER_TEMP
$setup = Start-Process "$env:RUNNER_TEMP/fcitx5-windows-0.1.5-setup.exe" -Wait -PassThru `
  -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/NOICONS','/DIR=C:\Fcitx5'
"setup exit=$($setup.ExitCode)"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms, System.Drawing
function Shot([string] $name) {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $bmp.Save("C:\ev\$name.png"); $g.Dispose(); $bmp.Dispose()
}
function Dump($el, $depth, $out) {
  if ($depth -gt 12) { return }
  $c = $el.Current
  $out.Add(('  ' * $depth) + "[$($c.ControlType.ProgrammaticName)] '$($c.Name)' $($c.BoundingRectangle)") | Out-Null
  $walker = [System.Windows.Automation.TreeWalker]::RawViewWalker
  $child = $walker.GetFirstChild($el)
  while ($child) { Dump $child ($depth + 1) $out; $child = $walker.GetNextSibling($child) }
}
$p = Start-Process C:\Fcitx5\bin\fcitx5-config.exe -PassThru
Start-Sleep 6
$root = [System.Windows.Automation.AutomationElement]::RootElement
$cond = New-Object System.Windows.Automation.PropertyCondition ([System.Windows.Automation.AutomationElement]::ProcessIdProperty), $p.Id
$win = $root.FindFirst([System.Windows.Automation.TreeScope]::Children, $cond)
"window: $($win.Current.Name) $($win.Current.BoundingRectangle)"
$out = New-Object System.Collections.Generic.List[string]
if ($win) { Dump $win 0 $out }
$out | Set-Content C:\ev\uia-main.txt
$out | Select-Object -First 120
Shot 'main'
Get-ChildItem C:\ev
