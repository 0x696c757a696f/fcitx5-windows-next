$ErrorActionPreference = 'Continue'
New-Item -ItemType Directory -Force C:\ev | Out-Null
gh release download v0.1.5 -R $env:GITHUB_REPOSITORY -p 'fcitx5-windows-0.1.5-setup.exe' -D $env:RUNNER_TEMP
$setup = Start-Process "$env:RUNNER_TEMP/fcitx5-windows-0.1.5-setup.exe" -Wait -PassThru `
  -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/NOICONS','/DIR=C:\Fcitx5'
"setup exit=$($setup.ExitCode)"
$control = 'C:\Fcitx5\bin\fcitx5-control.exe'
$data = Join-Path $env:LOCALAPPDATA 'Fcitx5'
New-Item -ItemType Directory -Force $data | Out-Null
# Plugins come from a standard user: the downloader refuses an elevated token.
$password = 'Diag-' + [guid]::NewGuid().ToString('N').Substring(0, 12) + '!a'
$secure = ConvertTo-SecureString $password -AsPlainText -Force
New-LocalUser -Name diaguser -Password $secure -PasswordNeverExpires | Out-Null
icacls $data /grant 'diaguser:(OI)(CI)F' /T /Q | Out-Null
New-Item -ItemType Directory -Force C:\t | Out-Null
icacls C:\t /grant 'diaguser:(OI)(CI)F' /T /Q | Out-Null
Set-Content C:\t\plugins.ps1 @"
`$env:TEMP = 'C:\t'; `$env:TMP = 'C:\t'
& '$control' --data-root '$data' --packages-refresh | Out-Null; "refresh=`$LASTEXITCODE"
foreach (`$id in 'fcitx5-hangul', 'fcitx5-chewing') { & '$control' --data-root '$data' --packages-install `$id | Out-Null; "`$id=`$LASTEXITCODE" }
"@
$p = Start-Process pwsh -Credential ([pscredential]::new('diaguser', $secure)) -LoadUserProfile -Wait -PassThru `
  -ArgumentList '-NoProfile','-File','C:\t\plugins.ps1' -RedirectStandardOutput C:\t\o.txt -RedirectStandardError C:\t\e.txt
Get-Content C:\t\o.txt, C:\t\e.txt
icacls $data /reset /T /Q | Out-Null
& $control --packages-list | ConvertFrom-Json | ForEach-Object packages | Where-Object installed_version | ForEach-Object { "$($_.id) $($_.state)" }

Start-Process C:\Fcitx5\bin\fcitx5-launcher.exe -ArgumentList '--background'
Start-Sleep 5
"status: $(& $control --status)"

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms, System.Drawing
$UIA = [System.Windows.Automation.AutomationElement]
function Shot([string] $name) {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $bmp.Save("C:\ev\$name.png"); $g.Dispose(); $bmp.Dispose()
}
function Tree($el) {
  $out = New-Object System.Collections.Generic.List[string]
  $walker = [System.Windows.Automation.TreeWalker]::RawViewWalker
  $child = $walker.GetFirstChild($el)
  while ($child) { $c = $child.Current; $out.Add("[$($c.ControlType.ProgrammaticName -replace 'ControlType.','')] '$($c.Name)' $($c.BoundingRectangle)"); $child = $walker.GetNextSibling($child) }
  $out
}
function Window { $script:root.FindFirst([System.Windows.Automation.TreeScope]::Children, (New-Object System.Windows.Automation.PropertyCondition $UIA::ProcessIdProperty, $script:settings.Id)) }
function Buttons([string] $name) {
  $w = Window
  $all = $w.FindAll([System.Windows.Automation.TreeScope]::Descendants, (New-Object System.Windows.Automation.PropertyCondition $UIA::NameProperty, $name))
  @($all | Where-Object { $_.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button })
}
function Invoke-Button([string] $name, [int] $index = 0) {
  $b = Buttons $name
  if ($b.Count -le $index) { "!! no button '$name' #$index (found $($b.Count))"; return }
  $b[$index].GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  "invoked '$name' #$index"
  Start-Sleep 2
}
function Step([string] $name) {
  "===== $name"
  Tree (Window) | Where-Object { $_ -notmatch "^\[Text\] '(Fcitx5|·|✎|◐|▤|◈|⚙)'" } | Select-Object -First 60
  "config: $((Get-Content (Join-Path $data 'config.toml') -Raw) -replace "`r?`n", ' | ')"
  "status: $(& $control --status | ConvertFrom-Json | ForEach-Object { "$($_.current_input_method_id) launcher=$($_.launcher_reachable) engine=$($_.engine_state)" })"
  Shot $name
}
$root = $UIA::RootElement
$settings = Start-Process C:\Fcitx5\bin\fcitx5-config.exe -PassThru
Start-Sleep 6
Step '01-open'
Invoke-Button 'Add'
Step '02-add-clicked'
