$ErrorActionPreference = 'Continue'
New-Item -ItemType Directory -Force C:\ev | Out-Null
gh release download v0.1.5 -R $env:GITHUB_REPOSITORY -p 'fcitx5-windows-0.1.5-setup.exe' -D $env:RUNNER_TEMP
$setup = Start-Process "$env:RUNNER_TEMP/fcitx5-windows-0.1.5-setup.exe" -Wait -PassThru `
  -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/NOICONS','/DIR=C:\Fcitx5'
"setup exit=$($setup.ExitCode)"
Get-Process fcitx5* -ErrorAction SilentlyContinue | Stop-Process -Force
$control = 'C:\Fcitx5\bin\fcitx5-control.exe'
$user = 'diaguser'
$profile = "C:\Users\$user"
$data = "$profile\AppData\Local\Fcitx5"
$password = 'Diag-' + [guid]::NewGuid().ToString('N').Substring(0, 12) + '!a'
$secure = ConvertTo-SecureString $password -AsPlainText -Force
New-LocalUser -Name $user -Password $secure -PasswordNeverExpires | Out-Null
Add-LocalGroupMember -Group Users -Member $user -ErrorAction SilentlyContinue
$cred = [pscredential]::new($user, $secure)
New-Item -ItemType Directory -Force C:\t | Out-Null
icacls C:\t /grant "${user}:(OI)(CI)F" /T /Q | Out-Null
$envPrefix = @"
`$env:USERPROFILE = '$profile'; `$env:LOCALAPPDATA = '$profile\AppData\Local'; `$env:APPDATA = '$profile\AppData\Roaming'
`$env:USERNAME = '$user'; `$env:TEMP = 'C:\t'; `$env:TMP = 'C:\t'
"@
function As-User([string] $body, [switch] $NoWait) {
  $file = "C:\t\as-$([guid]::NewGuid().ToString('N')).ps1"
  Set-Content $file ($envPrefix + "`n" + $body)
  $args = @{ FilePath = 'pwsh'; Credential = $cred; LoadUserProfile = $true; PassThru = $true
             ArgumentList = @('-NoProfile', '-File', $file); WorkingDirectory = 'C:\t' }
  if ($NoWait) { return Start-Process @args -WindowStyle Hidden }
  $p = Start-Process @args -RedirectStandardOutput "$file.out" -RedirectStandardError "$file.err"
  $p.WaitForExit()
  Get-Content "$file.out", "$file.err" -ErrorAction SilentlyContinue
}
As-User @"
& '$control' --packages-refresh | Out-Null; "refresh=`$LASTEXITCODE"
foreach (`$id in 'fcitx5-hangul', 'fcitx5-chewing') { & '$control' --packages-install `$id | Out-Null; "`$id=`$LASTEXITCODE" }
"@
As-User "& C:\Fcitx5\bin\fcitx5-launcher.exe --background" -NoWait | Out-Null
Start-Sleep 6
Get-Process fcitx5* -IncludeUserName | ForEach-Object { "proc $($_.Name) $($_.Id) $($_.UserName) $($_.Path)" }
As-User "& '$control' --status"
$gen = Get-ChildItem C:\Fcitx5\runtime -Recurse -Filter fcitx5-launcher.exe | Select-Object -First 1
As-User @"
`$p = Start-Process '$($gen.FullName)' -ArgumentList '--background' -PassThru -RedirectStandardError C:\t\launcher.err -RedirectStandardOutput C:\t\launcher.out
Start-Sleep 6
"exited=`$(`$p.HasExited) code=`$(if (`$p.HasExited) { `$p.ExitCode })"
Get-Content C:\t\launcher.err, C:\t\launcher.out
& '$control' --status
"@
Get-ChildItem "$data" -Recurse -Include *.log -ErrorAction SilentlyContinue | ForEach-Object { "--- $($_.FullName)"; Get-Content $_ -Tail 30 }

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
  $w = Window; if (-not $w) { return @() }
  $walker = [System.Windows.Automation.TreeWalker]::RawViewWalker
  $list = @(); $child = $walker.GetFirstChild($w)
  while ($child) { $list += $child; $child = $walker.GetNextSibling($child) }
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
  As-User "& '$control' --status" | ConvertFrom-Json -ErrorAction SilentlyContinue |
    ForEach-Object { "status: im=$($_.current_input_method_id) launcher=$($_.launcher_reachable) engine=$($_.engine_state)" }
  Shot $name
}
As-User "& C:\Fcitx5\bin\fcitx5-config.exe" -NoWait | Out-Null
Start-Sleep 8
Step '01-open'
$add = Find 'Add' 'Button'
if ($add) { ClickAt $add -56 }
Step '02-chevron-clicked'
[System.Windows.Forms.SendKeys]::SendWait('{DOWN}'); Start-Sleep 1
Step '02b-down-key'
[System.Windows.Forms.SendKeys]::SendWait(' '); Start-Sleep 1
Step '02c-space-key'
$h = Find 'Hangul'
if (-not $h) { $h = Find '한국어' }
if ($h) { ClickAt $h; Step '03-hangul-picked'; Invoke-Named 'Add'; Step '04-hangul-added' } else { '!! Hangul not offered' }
Invoke-Named 'Make default' 0
Step '05-make-default'
Invoke-Named 'Move up' 1
Step '06-move-up'
