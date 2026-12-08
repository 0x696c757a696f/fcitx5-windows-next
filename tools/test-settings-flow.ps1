[CmdletBinding()]
param(
  [string] $Version = '0.1.0',
  [string] $Channel = 'stable',
  [string] $EvidenceRoot = ''
)

# Drives the Settings input method page of a running portable copy the way a
# user does (add from the list, make default, move up, remove) and checks that
# config.toml and the running engine follow every step.

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$repoRoot = [IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot))
$outRoot = [IO.Path]::GetFullPath((Join-Path $repoRoot 'out'))
if (-not $EvidenceRoot) { $EvidenceRoot = Join-Path $outRoot 'settings-flow-evidence' }
$artifactSuffix = if ($Channel -eq 'stable') { '' } else { "-$Channel" }
$zip = Join-Path $outRoot "package/artifacts/fcitx5-windows-$Version$artifactSuffix-portable.zip"
if (-not (Test-Path -LiteralPath $zip -PathType Leaf)) { throw "Missing portable ZIP: $zip" }

$smokeRoot = Join-Path $outRoot ('settings-flow-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $smokeRoot, $EvidenceRoot | Out-Null
Expand-Archive -LiteralPath $zip -DestinationPath $smokeRoot
$app = Join-Path $smokeRoot 'Fcitx5'
$control = Join-Path $app 'bin/fcitx5-control.exe'
$configPath = Join-Path $app 'data/config.toml'

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms, System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class SettingsFlowMouse {
  [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] static extern void mouse_event(uint f, uint x, uint y, uint d, IntPtr e);
  public static void Click(int x, int y) {
    SetCursorPos(x, y); System.Threading.Thread.Sleep(80);
    mouse_event(2, 0, 0, 0, IntPtr.Zero); mouse_event(4, 0, 0, 0, IntPtr.Zero);
  }
}
'@
$UIA = [System.Windows.Automation.AutomationElement]

function Save-Screen([string] $Name) {
  $bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bitmap = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
  $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
  $graphics.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
  $bitmap.Save((Join-Path $EvidenceRoot "$Name.png"))
  $graphics.Dispose(); $bitmap.Dispose()
}

function Get-SettingsNodes {
  $nodes = @()
  $walker = [System.Windows.Automation.TreeWalker]::RawViewWalker
  foreach ($process in Get-Process fcitx5-config -ErrorAction SilentlyContinue) {
    $windows = $UIA::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children,
      (New-Object System.Windows.Automation.PropertyCondition $UIA::ProcessIdProperty, $process.Id))
    foreach ($window in $windows) {
      $child = $walker.GetFirstChild($window)
      while ($child) { $nodes += $child; $child = $walker.GetNextSibling($child) }
    }
  }
  $nodes
}

function Test-ControlType($Node, [string] $Type) {
  $Node.Current.ControlType.ProgrammaticName -eq "ControlType.$Type"
}

function Get-RowIds {
  @(Get-SettingsNodes | Where-Object {
      (Test-ControlType $_ 'Text') -and $_.Current.Name -cmatch '^[a-z][a-z0-9-]*$'
    } | ForEach-Object { $_.Current.Name })
}

function Get-Button([string] $Name) {
  @(Get-SettingsNodes | Where-Object { (Test-ControlType $_ 'Button') -and $_.Current.Name -eq $Name }) |
    Select-Object -First 1
}

# The button named $Name on the row that shows input method $Id.
function Get-RowButton([string] $Id, [string] $Name) {
  $nodes = Get-SettingsNodes
  $row = @($nodes | Where-Object { (Test-ControlType $_ 'Text') -and $_.Current.Name -ceq $Id }) |
    Select-Object -First 1
  if (-not $row) { throw "Settings shows no row for $Id." }
  $rowRect = $row.Current.BoundingRectangle
  $rowY = $rowRect.Y + $rowRect.Height / 2
  @($nodes | Where-Object { (Test-ControlType $_ 'Button') -and $_.Current.Name -eq $Name }) |
    Sort-Object { $rect = $_.Current.BoundingRectangle; [math]::Abs($rect.Y + $rect.Height / 2 - $rowY) } |
    Select-Object -First 1
}

function Invoke-Button($Button, [string] $What) {
  if (-not $Button) { throw "Settings has no button for: $What" }
  if (-not $Button.Current.IsEnabled) { throw "Settings button is disabled: $What" }
  $Button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  Start-Sleep -Milliseconds 800
}

function Get-InputMethodConfig {
  $text = if (Test-Path -LiteralPath $configPath) { [IO.File]::ReadAllText($configPath) } else { '' }
  $section = [regex]::Match($text, '(?ms)^\[input_methods\]\s*$(.*?)(?=^\[|\z)').Groups[1].Value
  $enabled = @([regex]::Matches([regex]::Match($section, '(?m)^enabled\s*=\s*\[([^\]]*)\]').Groups[1].Value,
    '"([^"]+)"') | ForEach-Object { $_.Groups[1].Value })
  [pscustomobject]@{
    Enabled = $enabled
    Default = [regex]::Match($section, '(?m)^default\s*=\s*"([^"]*)"').Groups[1].Value
  }
}

function Get-EngineInputMethod {
  $line = @(& $control --status 2>$null) | Where-Object { "$_".StartsWith('{') } | Select-Object -Last 1
  if (-not $line) { return '' }
  $status = $line | ConvertFrom-Json
  if (-not $status.launcher_reachable) { return '' }
  "$($status.current_input_method_id)"
}

function Wait-Until([string] $What, [scriptblock] $Condition, [int] $Seconds = 15) {
  $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
  while ([DateTime]::UtcNow -lt $deadline) {
    if (& $Condition) { Write-Host "ok: $What"; return }
    Start-Sleep -Milliseconds 500
  }
  $config = Get-InputMethodConfig
  $status = @(& $control --status 2>&1) -join ' '
  $processes = @(Get-Process fcitx5* -ErrorAction SilentlyContinue | ForEach-Object {
      $links = @(fsutil hardlink list $_.Path 2>$null).Count
      "$($_.Name)@$($_.Path) links=$links"
    }) -join ','
  $processes += ' pipes=' + (@(Get-ChildItem \\.\pipe\ | Where-Object Name -match 'Fcitx5' | ForEach-Object Name) -join ';')
  $processes += ' reparse=' + (@(Get-Item -LiteralPath $smokeRoot, $outRoot, $repoRoot | ForEach-Object { "$($_.FullName):$($_.LinkType)" }) -join ';')
  throw ("Settings flow failed: $What. config enabled=[$($config.Enabled -join ',')] " +
    "default=$($config.Default) rows=[$((Get-RowIds) -join ',')] processes=[$processes] status=$status")
}

# Picks $Id in the input method drop-down next to Add and adds it. The
# drop-down is not exposed to UI Automation, so walk it with the keyboard and
# undo any other input method it adds on the way.
function Add-InputMethod([string] $Id) {
  for ($attempt = 0; $attempt -lt 16; $attempt++) {
    $add = Get-Button 'Add'
    if (-not $add) { throw 'Settings shows no Add button.' }
    $rect = $add.Current.BoundingRectangle
    [SettingsFlowMouse]::Click([int]($rect.X + $rect.Width / 2) - 110, [int]($rect.Y + $rect.Height / 2))
    Start-Sleep -Milliseconds 800
    for ($i = 0; $i -lt $attempt; $i++) {
      [System.Windows.Forms.SendKeys]::SendWait('{DOWN}'); Start-Sleep -Milliseconds 150
    }
    [System.Windows.Forms.SendKeys]::SendWait('{ENTER}'); Start-Sleep -Milliseconds 500
    $before = Get-RowIds
    Invoke-Button (Get-Button 'Add') 'Add'
    $added = @(Get-RowIds | Where-Object { $before -notcontains $_ })
    if ($added -contains $Id) { return }
    foreach ($other in $added) { Invoke-Button (Get-RowButton $other 'Remove') "Remove $other" }
  }
  throw "Settings could not add $Id from its input method list."
}

function Stop-FlowProcesses {
  $prefix = [IO.Path]::GetFullPath($smokeRoot).TrimEnd('\') + '\'
  Get-CimInstance Win32_Process |
    Where-Object { $_.ExecutablePath -and
      [IO.Path]::GetFullPath($_.ExecutablePath).StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) } |
    ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
}

try {
  # The archive leaves the runtime generation out; create it the way the
  # first start does, then start the service as the desktop tests do.
  & (Join-Path $app 'bin/fcitx5-updater.exe') --materialize-runtime-generation $app | Out-Null
  if ($LASTEXITCODE -ne 0) { throw 'Portable runtime materialization failed.' }
  Start-Process -FilePath (Join-Path $app 'bin/fcitx5-launcher.exe') -ArgumentList '--background' | Out-Null
  Wait-Until 'the input method service answers with an input method' {
    (Get-EngineInputMethod) -ne ''
  } 90
  Start-Process -FilePath (Join-Path $app 'Fcitx5 Settings.exe') | Out-Null
  Wait-Until 'Settings opens on the input method page' { (Get-RowIds) -contains 'pinyin' } 60
  Save-Screen '01-opened'

  Add-InputMethod 'shuangpin'
  Wait-Until 'adding saves the input method' { (Get-InputMethodConfig).Enabled -contains 'shuangpin' }
  Save-Screen '02-added'

  Invoke-Button (Get-RowButton 'shuangpin' 'Make default') 'Make default shuangpin'
  Wait-Until 'Make default saves the default' { (Get-InputMethodConfig).Default -eq 'shuangpin' }
  Wait-Until 'the engine switches to the new default' { (Get-EngineInputMethod) -eq 'shuangpin' }
  Save-Screen '03-default'

  Invoke-Button (Get-RowButton 'shuangpin' 'Move up') 'Move up shuangpin'
  Wait-Until 'Move up saves the order' {
    $enabled = (Get-InputMethodConfig).Enabled
    $enabled.IndexOf('shuangpin') -ge 0 -and $enabled.IndexOf('shuangpin') -lt $enabled.IndexOf('pinyin')
  }
  Save-Screen '04-moved'

  Invoke-Button (Get-RowButton 'pinyin' 'Make default') 'Make default pinyin'
  Wait-Until 'switching the default back saves it' { (Get-InputMethodConfig).Default -eq 'pinyin' }
  Wait-Until 'the engine switches back' { (Get-EngineInputMethod) -eq 'pinyin' }

  Invoke-Button (Get-RowButton 'shuangpin' 'Remove') 'Remove shuangpin'
  Wait-Until 'Remove saves the list' { (Get-InputMethodConfig).Enabled -notcontains 'shuangpin' }
  Wait-Until 'Settings drops the removed row' { (Get-RowIds) -notcontains 'shuangpin' }
  Save-Screen '05-removed'
  Write-Host 'Settings input method flow passed.'
} catch {
  try { Save-Screen 'failure' } catch { Write-Warning "No failure screenshot: $_" }
  throw
} finally {
  Stop-FlowProcesses
  Remove-Item -LiteralPath $smokeRoot -Recurse -Force -ErrorAction SilentlyContinue
}
