[CmdletBinding()]
param(
  # An extracted portable package: the directory holding portable.flag and bin/.
  [Parameter(Mandatory)] [string] $PortableRoot,
  [Parameter(Mandatory)] [string] $OutputDirectory,
  [string] $Locale = 'zh-CN',
  # How many wheel steps to follow each page down.
  [int] $MaxScrollSteps = 4
)

# Captures every page of the real Settings window of a running portable copy,
# in light and dark mode, and once more in light at 150 % display scaling:
# settings-<mode>-<n>-<page>[-options][-<scroll step>].png. The
# pages are reached the way a user reaches them, by clicking the sidebar, and
# each one is followed down with the mouse wheel until the picture stops
# changing, so the images show what is below the fold too.

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$root = [IO.Path]::GetFullPath($PortableRoot)
$settings = Join-Path $root 'Fcitx5 Settings.exe'
$config = Join-Path $root 'bin/fcitx5-config.exe'
$control = Join-Path $root 'bin/fcitx5-control.exe'
foreach ($required in @($settings, $config, $control, (Join-Path $root 'portable.flag'))) {
  if (-not (Test-Path -LiteralPath $required)) { throw "Portable package is missing: $required" }
}
$repoRoot = [IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot))
$labels = Get-Content -LiteralPath (Join-Path $repoRoot "locales/$Locale.json") -Raw | ConvertFrom-Json
$pages = @('nav.general', 'nav.appearance', 'nav.packages', 'nav.rime', 'nav.fcitx', 'nav.system') | ForEach-Object {
  [pscustomobject]@{ Key = $_.Substring(4); Label = [string]$labels.$_ }
}
# Pages with option pages behind a button, and that button's label.
$subpages = @{
  general = [string]$labels.'settings.input.options'
  fcitx   = [string]$labels.'settings.fcitx.global'
}
$output = [IO.Path]::GetFullPath($OutputDirectory)
$script:scale = 1.0
New-Item -ItemType Directory -Force -Path $output | Out-Null
$configPath = Join-Path $root 'data/config.toml'

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing, System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

public static class SettingsCaptureNative {
    public delegate bool EnumWindowsProc(IntPtr window, IntPtr parameter);

    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left; public int Top; public int Right; public int Bottom; }

    [DllImport("user32.dll")] private static extern bool EnumWindows(EnumWindowsProc callback, IntPtr parameter);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out RECT rectangle);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint action, int parameter,
        IntPtr value, uint flags);
    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] private static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] private static extern void mouse_event(uint flags, uint x, uint y, int data, IntPtr extra);
    [DllImport("user32.dll")] public static extern IntPtr GetDC(IntPtr window);
    [DllImport("user32.dll")] public static extern int ReleaseDC(IntPtr window, IntPtr deviceContext);
    [DllImport("gdi32.dll")] public static extern bool BitBlt(IntPtr destination, int x, int y, int width,
        int height, IntPtr source, int sourceX, int sourceY, uint rasterOperation);

    public static IntPtr FindVisibleWindow(uint expectedProcessId) {
        IntPtr result = IntPtr.Zero;
        EnumWindows((window, parameter) => {
            uint processId;
            GetWindowThreadProcessId(window, out processId);
            if (processId == expectedProcessId && IsWindowVisible(window)) { result = window; return false; }
            return true;
        }, IntPtr.Zero);
        return result;
    }

    public static void Click(int x, int y) {
        SetCursorPos(x, y); System.Threading.Thread.Sleep(80);
        mouse_event(2, 0, 0, 0, IntPtr.Zero); mouse_event(4, 0, 0, 0, IntPtr.Zero);
    }

    public static void Wheel(int x, int y, int notches) {
        SetCursorPos(x, y); System.Threading.Thread.Sleep(80);
        mouse_event(0x0800, 0, 0, notches * 120, IntPtr.Zero);
    }
}
'@
[void][SettingsCaptureNative]::SetProcessDpiAwarenessContext([IntPtr](-4))

function Invoke-Config([string[]] $Arguments) {
  $process = Start-Process -FilePath $config -ArgumentList (@('--config', "`"$configPath`"") + $Arguments) `
    -Wait -PassThru -WindowStyle Hidden
  if ($process.ExitCode -ne 0) { throw "fcitx5-config $($Arguments -join ' ') exited with $($process.ExitCode)." }
}

function Get-WindowBitmap([SettingsCaptureNative+RECT] $rectangle) {
  $width = $rectangle.Right - $rectangle.Left
  $height = $rectangle.Bottom - $rectangle.Top
  $bitmap = [Drawing.Bitmap]::new($width, $height, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
  $graphics = [Drawing.Graphics]::FromImage($bitmap)
  try {
    $target = $graphics.GetHdc()
    $source = [SettingsCaptureNative]::GetDC([IntPtr]::Zero)
    try {
      if (-not [SettingsCaptureNative]::BitBlt($target, 0, 0, $width, $height, $source,
          $rectangle.Left, $rectangle.Top, 0x40CC0020)) {
        throw 'BitBlt could not capture the Settings window.'
      }
    } finally {
      [void][SettingsCaptureNative]::ReleaseDC([IntPtr]::Zero, $source)
      $graphics.ReleaseHdc($target)
    }
  } finally {
    $graphics.Dispose()
  }
  $bitmap
}

function Get-BitmapHash([Drawing.Bitmap] $bitmap) {
  $stream = [IO.MemoryStream]::new()
  try {
    $bitmap.Save($stream, [Drawing.Imaging.ImageFormat]::Bmp)
    [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($stream.ToArray()))
  } finally {
    $stream.Dispose()
  }
}

# The sidebar label of a page, as UI Automation reports it.
function Get-NavigationPoint([uint32] $processId, [string] $label, [SettingsCaptureNative+RECT] $rectangle) {
  $automation = [System.Windows.Automation.AutomationElement]
  $window = $automation::RootElement.FindFirst([System.Windows.Automation.TreeScope]::Children,
    (New-Object System.Windows.Automation.PropertyCondition $automation::ProcessIdProperty, ([int]$processId)))
  if (-not $window) { return $null }
  $named = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants,
    (New-Object System.Windows.Automation.PropertyCondition $automation::NameProperty, $label))
  foreach ($element in $named) {
    $bounds = $element.Current.BoundingRectangle
    if ($bounds.IsEmpty -or $bounds.Width -le 0) { continue }
    if ($bounds.X + $bounds.Width / 2 -lt $rectangle.Left + 200 * $script:scale) {
      return [pscustomobject]@{ X = [int]($bounds.X + $bounds.Width / 2); Y = [int]($bounds.Y + $bounds.Height / 2) }
    }
  }
  $null
}

# The first control with this name in the content area, right of the sidebar.
function Get-ContentPoint([uint32] $processId, [string] $label, [SettingsCaptureNative+RECT] $rectangle) {
  $automation = [System.Windows.Automation.AutomationElement]
  $window = $automation::RootElement.FindFirst([System.Windows.Automation.TreeScope]::Children,
    (New-Object System.Windows.Automation.PropertyCondition $automation::ProcessIdProperty, ([int]$processId)))
  if (-not $window) { return $null }
  $named = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants,
    (New-Object System.Windows.Automation.PropertyCondition $automation::NameProperty, $label))
  $best = $null
  foreach ($element in $named) {
    $bounds = $element.Current.BoundingRectangle
    if ($bounds.IsEmpty -or $bounds.Width -le 0) { continue }
    if ($bounds.X -lt $rectangle.Left + 200 * $script:scale -or
        $bounds.Y -lt $rectangle.Top + 48 * $script:scale -or
        $bounds.Y + $bounds.Height -gt $rectangle.Bottom - 56 * $script:scale) { continue }
    if (-not $best -or $bounds.Y -lt $best.Y) {
      $best = [pscustomobject]@{ X = [int]($bounds.X + $bounds.Width / 2); Y = [int]($bounds.Y + $bounds.Height / 2) }
    }
  }
  $best
}

# Captures what is shown, then follows it down with the wheel until the
# picture stops changing: <prefix>.png, <prefix>-1.png, ...
function Save-PageCaptures([SettingsCaptureNative+RECT] $rectangle, [string] $prefix) {
  $contentX = $rectangle.Left + [int](($rectangle.Right - $rectangle.Left) * 0.6)
  $contentY = $rectangle.Top + [int](($rectangle.Bottom - $rectangle.Top) * 0.5)
  $previous = ''
  for ($step = 0; $step -le $MaxScrollSteps; $step++) {
    if ($step -gt 0) {
      [SettingsCaptureNative]::Wheel($contentX, $contentY, -4)
      Start-Sleep -Milliseconds 700
    }
    $bitmap = Get-WindowBitmap $rectangle
    try {
      $hash = Get-BitmapHash $bitmap
      if ($hash -eq $previous) { break }
      $previous = $hash
      $suffix = if ($step -eq 0) { '' } else { "-$step" }
      $bitmap.Save((Join-Path $output "$prefix$suffix.png"), [Drawing.Imaging.ImageFormat]::Png)
    } finally {
      $bitmap.Dispose()
    }
  }
}

# Display scaling in 25 % steps above the display's recommended value, the
# setting behind Settings > Display > Scale. It applies at once to programs
# started afterwards.
function Set-DisplayScaleSteps([int] $steps) {
  $SPI_SETLOGICALDPIOVERRIDE = 0x009F
  $changed = [SettingsCaptureNative]::SystemParametersInfo($SPI_SETLOGICALDPIOVERRIDE, $steps, [IntPtr]::Zero, 1)
  Start-Sleep -Seconds 2
  $changed
}

function Stop-PortableProcesses {
  $prefix = $root.TrimEnd('\') + '\'
  Get-CimInstance Win32_Process |
    Where-Object { $_.ExecutablePath -and
      [IO.Path]::GetFullPath($_.ExecutablePath).StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) } |
    ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
}

# Hosted runners start at 1024x768, smaller than the Settings window.
try { Set-DisplayResolution -Width 1920 -Height 1080 -Force | Out-Null } catch { Write-Warning "Display resolution unchanged: $_" }

try {
  # The engine reads the language when it starts.
  New-Item -ItemType Directory -Force -Path (Split-Path -Parent $configPath) | Out-Null
  Invoke-Config @('set', 'ui.language', $Locale)
  & (Join-Path $root 'bin/fcitx5-updater.exe') --materialize-runtime-generation $root | Out-Null
  if ($LASTEXITCODE -ne 0) { throw 'Portable runtime materialization failed.' }
  Start-Process -FilePath (Join-Path $root 'bin/fcitx5-launcher.exe') -ArgumentList '--background' | Out-Null
  $deadline = [DateTime]::UtcNow.AddSeconds(90)
  $ready = $false
  while (-not $ready -and [DateTime]::UtcNow -lt $deadline) {
    $line = @(& $control --status 2>$null) | Where-Object { "$_".StartsWith('{') } | Select-Object -Last 1
    $ready = $line -and ($line | ConvertFrom-Json).current_input_method_id
    if (-not $ready) { Start-Sleep -Milliseconds 500 }
  }
  if (-not $ready) { Write-Warning 'The input method service did not answer; capturing Settings without it.' }

  # The third pass repeats the light pages at 150 % display scaling, which
  # shows whether a layout clips or overlaps when everything is half as big
  # again.
  foreach ($pass in @(
      @{ Name = 'light'; Mode = 'light'; ScaleSteps = 0 },
      @{ Name = 'dark'; Mode = 'dark'; ScaleSteps = 0 },
      @{ Name = 'light-150'; Mode = 'light'; ScaleSteps = 2 })) {
    $mode = $pass.Name
    $script:scale = 1.0 + 0.25 * $pass.ScaleSteps
    if ($pass.ScaleSteps -ne 0 -and -not (Set-DisplayScaleSteps $pass.ScaleSteps)) {
      Write-Warning "Display scaling unchanged; skipping the $mode pass."
      continue
    }
    Invoke-Config @('set', 'appearance.mode', $pass.Mode)
    Start-Process -FilePath $settings | Out-Null
    $process = $null
    try {
      # "Fcitx5 Settings.exe" is a small starter; the window belongs to the
      # fcitx5-config.exe it runs.
      $window = [IntPtr]::Zero
      for ($attempt = 0; $attempt -lt 400 -and $window -eq [IntPtr]::Zero; $attempt++) {
        foreach ($candidate in Get-Process fcitx5-config -ErrorAction SilentlyContinue) {
          $window = [SettingsCaptureNative]::FindVisibleWindow([uint32]$candidate.Id)
          if ($window -ne [IntPtr]::Zero) { $process = $candidate; break }
        }
        Start-Sleep -Milliseconds 50
      }
      if ($window -eq [IntPtr]::Zero) { throw 'The Settings window was not shown.' }
      [void][SettingsCaptureNative]::SetForegroundWindow($window)
      # The plugin list and the option pages load in the background.
      Start-Sleep -Seconds 8
      $rectangle = [SettingsCaptureNative+RECT]::new()
      if (-not [SettingsCaptureNative]::GetWindowRect($window, [ref]$rectangle)) { throw 'GetWindowRect failed.' }

      for ($index = 0; $index -lt $pages.Count; $index++) {
        $page = $pages[$index]
        $point = Get-NavigationPoint ([uint32]$process.Id) $page.Label $rectangle
        if (-not $point) {
          # Sidebar rows are 40 px high, 4 px apart, under the 48 px title bar.
          $point = [pscustomobject]@{ X = $rectangle.Left + 98; Y = $rectangle.Top + 49 + 12 + 20 + 44 * $index }
          Write-Warning "UI Automation shows no '$($page.Label)' label; clicking its expected place."
        }
        [SettingsCaptureNative]::Click($point.X, $point.Y)
        Start-Sleep -Milliseconds 1500
        Save-PageCaptures $rectangle "settings-$mode-$($index + 1)-$($page.Key)"

        # The option pages behind a page: the first control with the
        # page's entry label, captured the same way, then back through the sidebar.
        if ($subpages.ContainsKey($page.Key)) {
          $button = Get-ContentPoint ([uint32]$process.Id) $subpages[$page.Key] $rectangle
          if ($button) {
            [SettingsCaptureNative]::Click($button.X, $button.Y)
            Start-Sleep -Milliseconds 2500
            Save-PageCaptures $rectangle "settings-$mode-$($index + 1)-$($page.Key)-options"
            [SettingsCaptureNative]::Click($point.X, $point.Y)
            Start-Sleep -Milliseconds 800
          } else {
            Write-Warning "No '$($subpages[$page.Key])' button on the $($page.Key) page."
          }
        }
      }
    } finally {
      Get-Process fcitx5-config -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
      Start-Sleep -Milliseconds 500
      if ($pass.ScaleSteps -ne 0) { [void](Set-DisplayScaleSteps 0) }
    }
  }
  Write-Host "Settings screenshots written to $output"
  Get-ChildItem -LiteralPath $output -Filter '*.png' | ForEach-Object { Write-Host "  $($_.Name)" }
} finally {
  Stop-PortableProcesses
}
