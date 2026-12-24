[CmdletBinding()]
param(
  # Chromium browsers to type into. Others can be added for a closer look.
  [string[]] $Browser = @("${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe"),
  [string] $Firefox = '',
  # Store apps to type into: a name, then the address that opens the app.
  [hashtable] $StoreApp = @{},
  # Only the programs with these names.
  [string[]] $Only
)

# Types into real programs through the installed input method, the way a
# keyboard does, and checks every key that ends a composition. Programs bring
# keys to an input method in different ways: Chromium sends only key-down and
# key-up, others ask first. Needs an installed copy that types Chinese by
# default, and a desktop session.

Set-StrictMode -Version Latest
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') {
  throw 'test-app-typing.ps1 changes the session keyboard and sends keys; it only runs in CI.'
}

Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text; using System.Threading;
[ComImport, Guid("71c6e74c-0f28-11d8-a82a-00065b84435c"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IInputProcessorProfileMgr {
  [PreserveSig] int ActivateProfile(uint type, ushort language, ref Guid clsid, ref Guid profile, IntPtr layout, uint flags);
}
[ComImport, Guid("1F02B6C5-7842-4EE6-8A0B-9A24183A95CA"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IInputProcessorProfiles {
  void Skip0(); void Skip1(); void Skip2(); void Skip3(); void Skip4();
  void Skip5(); void Skip6(); void Skip7(); void Skip8(); void Skip9();
  void GetCurrentLanguage(out ushort language);
  [PreserveSig] int ChangeCurrentLanguage(ushort language);
}
public static class AppTyping {
  [StructLayout(LayoutKind.Explicit, Size = 40)] struct Input {
    [FieldOffset(0)] public uint Type; [FieldOffset(8)] public ushort Key;
    [FieldOffset(10)] public ushort Scan; [FieldOffset(12)] public uint Flags;
  }
  [DllImport("user32.dll")] static extern uint SendInput(uint count, Input[] inputs, int size);
  [DllImport("user32.dll")] static extern uint MapVirtualKey(uint code, uint type);
  [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr window);
  [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
  [DllImport("user32.dll")] static extern bool AttachThreadInput(uint from, uint to, bool attach);
  [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder text, int size);
  [DllImport("input.dll", CharSet = CharSet.Unicode)] static extern bool InstallLayoutOrTip(string id, uint flags);
  [DllImport("input.dll", CharSet = CharSet.Unicode)] static extern bool SetDefaultLayoutOrTip(string id, uint flags);
  public static void UseInputMethod() {
    const string id = "0804:{3A21B9E2-4F47-4C36-8BFA-91D7D3B3E901}{6C2AC726-7703-4B65-89AF-A77E9E0DA102}";
    if (!InstallLayoutOrTip(id, 0) || !SetDefaultLayoutOrTip(id, 0)) throw new Exception("The input method could not become the default.");
    var profiles = Activator.CreateInstance(System.Type.GetTypeFromCLSID(new Guid("33C53A50-F456-4884-B049-85FD643ECFED")));
    Guid service = new Guid("3a21b9e2-4f47-4c36-8bfa-91d7d3b3e901"), profile = new Guid("6c2ac726-7703-4b65-89af-a77e9e0da102");
    int language = ((IInputProcessorProfiles)profiles).ChangeCurrentLanguage(0x0804);
    int active = ((IInputProcessorProfileMgr)profiles).ActivateProfile(1, 0x0804, ref service, ref profile, IntPtr.Zero, 0x20000001);
    if (language != 0 || active != 0) throw new Exception("The input method did not activate: " + language.ToString("x") + " " + active.ToString("x"));
  }
  static void Send(ushort key, bool up) {
    var input = new Input[1];
    input[0].Type = 1; input[0].Key = key; input[0].Scan = (ushort)MapVirtualKey(key, 0); input[0].Flags = up ? 2u : 0u;
    if (SendInput(1, input, Marshal.SizeOf(typeof(Input))) != 1) throw new Exception("SendInput was refused.");
  }
  public static void Tap(ushort key, int holdMilliseconds) {
    Send(key, false); Thread.Sleep(holdMilliseconds); Send(key, true); Thread.Sleep(60);
  }
  public static void Press(ushort key) { Send(key, false); Thread.Sleep(25); }
  public static void Release(ushort key) { Send(key, true); Thread.Sleep(25); }
  public static void TypeFast(string letters) {
    foreach (char letter in letters) { Send(letter, false); Send(letter, true); Thread.Sleep(5); }
  }
  public static void TypeKeys(string letters) { foreach (char letter in letters) Tap(letter, 25); }
  public static bool Focus(IntPtr window) {
    for (int attempt = 0; attempt < 30; attempt++) {
      if (HasKeyboard(window)) return true;
      uint process, thread = GetWindowThreadProcessId(GetForegroundWindow(), out process), own = GetCurrentThreadId();
      if (thread != 0) AttachThreadInput(own, thread, true);
      Send(0x12, false); Send(0x12, true); SetForegroundWindow(window);
      if (thread != 0) AttachThreadInput(own, thread, false);
      Thread.Sleep(100);
      if (GetForegroundWindow() == window) return true;
    }
    return false;
  }
  public static bool HasKeyboard(IntPtr window) { return GetForegroundWindow() == window; }
  public static string Front() { return "'" + Title(GetForegroundWindow()) + "'"; }
  public static string Title(IntPtr window) {
    var text = new StringBuilder(512); GetWindowText(window, text, text.Capacity); return text.ToString();
  }
}
'@

$work = Join-Path $env:RUNNER_TEMP ('app-typing-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work | Out-Null
$page = Join-Path $work 'page.html'
Set-Content -LiteralPath $page -Encoding utf8 -Value @'
<!doctype html><meta charset="utf-8"><title>[]</title><textarea id="text" autofocus></textarea>
<script>
const text = document.getElementById('text'); let mark = '';
const show = () => { document.title = '[' + text.value.replace(/\n/g, '|') + ']' + mark; };
text.addEventListener('compositionstart', () => { mark = '*'; show(); });
text.addEventListener('compositionend', () => { mark = ''; show(); });
text.addEventListener('input', show); text.focus(); show();
</script>
'@
$windowScript = Join-Path $work 'window.ps1'
Set-Content -LiteralPath $windowScript -Encoding utf8 -Value @'
param([string] $Kind)
if ($Kind -eq 'wpf') {
  Add-Type -AssemblyName PresentationFramework
  $window = New-Object Windows.Window
  $window.Title = '[]'; $window.Width = 500; $window.Height = 300
  $box = New-Object Windows.Controls.TextBox
  $window.Content = $box
  $box.Add_TextChanged({ $window.Title = '[' + $box.Text + ']' })
  $window.Add_ContentRendered({ $window.Activate(); $box.Focus() })
  $window.ShowDialog()
  return
}
Add-Type -AssemblyName System.Windows.Forms
$window = New-Object Windows.Forms.Form
$window.Text = '[]'; $window.Width = 500
$box = if ($Kind -eq 'rich') { New-Object Windows.Forms.RichTextBox } else { New-Object Windows.Forms.TextBox }
$box.Dock = 'Fill'
$window.Controls.Add($box)
$box.Add_TextChanged({ $window.Text = '[' + $box.Text + ']' })
$window.Add_Shown({ $window.Activate(); $box.Focus() })
[Windows.Forms.Application]::Run($window)
'@

function Start-TextWindow([string] $Kind, [string] $System = 'System32') {
  $start = New-Object Diagnostics.ProcessStartInfo `
    "$env:SystemRoot\$System\WindowsPowerShell\v1.0\powershell.exe", `
    "-NoProfile -STA -ExecutionPolicy Bypass -File `"$windowScript`" $Kind"
  $start.UseShellExecute = $false
  # Only the console is left out; the text window opens as usual.
  $start.CreateNoWindow = $true
  [Diagnostics.Process]::Start($start) | Out-Null
}

$apps = [ordered]@{}
foreach ($path in $Browser) {
  $name = [IO.Path]::GetFileNameWithoutExtension($path)
  $apps["Chromium ($name)"] = {
    Start-Process $path -ArgumentList @("--app=file:///$($page.Replace('\', '/'))",
      "--user-data-dir=$work\$name", '--no-first-run')
  }.GetNewClosure()
}
if ($Firefox) {
  $apps['Firefox'] = {
    New-Item -ItemType Directory -Path "$work\firefox" | Out-Null
    # No welcome page and no terms of use in front of the test page.
    Set-Content -LiteralPath "$work\firefox\user.js" -Encoding ascii -Value @(
      'user_pref("browser.aboutwelcome.enabled", false);'
      'user_pref("browser.preonboarding.enabled", false);'
      'user_pref("datareporting.policy.dataSubmissionPolicyBypassNotification", true);'
      'user_pref("browser.shell.checkDefaultBrowser", false);')
    Start-Process $Firefox -ArgumentList @('-no-remote', '-profile', "$work\firefox",
      '-new-window', "file:///$($page.Replace('\', '/'))")
  }
}
$apps['WPF text box'] = { Start-TextWindow 'wpf' }
$apps['Win32 text box'] = { Start-TextWindow 'edit' }
$apps['Win32 rich text box'] = { Start-TextWindow 'rich' }
$apps['32-bit text box'] = { Start-TextWindow 'edit' 'SysWOW64' }

$back = 0x08; # Apps of the modern Windows shell show no text in their title, so the text comes
# from their first text box. Settings is part of every Windows.
$modern = [ordered]@{ 'Windows Settings' = 'ms-settings:' }
foreach ($name in $StoreApp.Keys) { $modern[$name] = $StoreApp[$name] }
foreach ($name in $modern.Keys) { $apps[$name] = $null }

$ui = [Windows.Automation.AutomationElement]
$isTextBox = New-Object Windows.Automation.AndCondition(
  (New-Object Windows.Automation.PropertyCondition($ui::ControlTypeProperty, [Windows.Automation.ControlType]::Edit)),
  (New-Object Windows.Automation.PropertyCondition($ui::IsEnabledProperty, $true)))

function Open-ModernApp([string] $Address) {
  $known = @($ui::RootElement.FindAll('Children', [Windows.Automation.Condition]::TrueCondition) |
    ForEach-Object { $_.Current.NativeWindowHandle })
  Start-Process $Address
  foreach ($attempt in 1..80) {
    Start-Sleep -Milliseconds 500
    foreach ($candidate in $ui::RootElement.FindAll('Children', [Windows.Automation.Condition]::TrueCondition)) {
      try {
        if ($known -contains $candidate.Current.NativeWindowHandle) { continue }
        $box = $candidate.FindFirst('Descendants', $isTextBox)
        if ($box) {
          return @{ Window = [IntPtr] $candidate.Current.NativeWindowHandle; Box = $box; Id = $box.Current.ProcessId }
        }
      } catch [Windows.Automation.ElementNotAvailableException] { continue }
    }
  }
  $null
}

# What the program shows, in the form of the test page's title.
function Get-Shown {
  if (-not $script:box) { return [AppTyping]::Title($window) }
  '[' + $script:box.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value + ']'
}

$enter = 0x0D; $escape = 0x1B; $space = 0x20; $leftShift = 0xA0; $rightShift = 0xA1

# Whether the window shows exactly this text with nothing left to commit. A
# browser may add its own name to the title.
function Test-Text([string] $Text) {
  $title = Get-Shown
  $title.StartsWith("[$Text]", [StringComparison]::Ordinal) -and
    -not $title.StartsWith("[$Text]*", [StringComparison]::Ordinal)
}

function Wait-Text([string] $Text, [int] $Milliseconds = 4000) {
  $deadline = [DateTime]::UtcNow.AddMilliseconds($Milliseconds)
  do {
    if (Test-Text $Text) { return $true }
    Start-Sleep -Milliseconds 100
  } while ([DateTime]::UtcNow -lt $deadline)
  $false
}

# What each step types first, the keys that end it and the text they add.
$steps = @(
  @{ Name = 'Enter'; Type = 'NIHAO'; Keys = { [AppTyping]::Tap($enter, 40) }; Text = 'nihao' }
  @{ Name = 'Space'; Type = 'NIHAO'; Keys = { [AppTyping]::Tap($space, 40) }; Text = '你好' }
  @{ Name = 'Escape'; Type = 'NIHAO'; Keys = { [AppTyping]::Tap($escape, 40) }; Text = '' }
  @{ Name = 'Backspace, then Space'; Type = 'NIHAOX'
    Keys = { [AppTyping]::Tap($back, 40); [AppTyping]::Tap($space, 40) }; Text = '你好' }
  @{ Name = 'fast typing'; Type = ''
    Keys = { [AppTyping]::TypeFast("NIHAO "); [AppTyping]::TypeFast("NIHAO ") }; Text = '你好你好' }
  @{ Name = 'Shift'; Type = 'NIHAO'; Keys = { [AppTyping]::Tap($leftShift, 60) }; Text = 'nihao' }
  @{ Name = 'English after Shift'; Type = 'XY'; Keys = {}; Text = 'xy' }
  # Shift held for a capital letter is no switch.
  @{ Name = 'capital letter'; Type = ''
    Keys = {
      [AppTyping]::Press($leftShift); [AppTyping]::Tap(0x5A, 30); [AppTyping]::Release($leftShift)
      [AppTyping]::TypeKeys('Z')
    }; Text = 'Zz' }
  @{ Name = 'Chinese after Shift'; Type = ''
    Keys = {
      [AppTyping]::Tap($leftShift, 60); [AppTyping]::TypeKeys('NIHAO'); Start-Sleep -Milliseconds 200
      [AppTyping]::Tap($space, 40)
    }; Text = '你好' }
  @{ Name = 'right Shift, held for 0.8 s'; Type = 'NIHAO'
    Keys = { [AppTyping]::Tap($rightShift, 800); [AppTyping]::Tap($leftShift, 60) }; Text = 'nihao' }
  # A quick typist presses Shift before the last letter is up again.
  @{ Name = 'Shift over the last letter'; Type = 'NIHA'
    Keys = {
      [AppTyping]::Press(0x4F); [AppTyping]::Press($leftShift)
      [AppTyping]::Release(0x4F); [AppTyping]::Release($leftShift)
      Start-Sleep -Milliseconds 100; [AppTyping]::Tap($leftShift, 60)
    }; Text = 'nihao' }
  @{ Name = 'Shift ten times in a row'; Type = ''
    Keys = {
      foreach ($round in 1..5) {
        [AppTyping]::TypeKeys('NIHAO'); [AppTyping]::Tap($leftShift, 60); [AppTyping]::Tap($leftShift, 60)
      }
    }; Text = 'nihao' * 5 })

$modern['Store app'] = & (Join-Path $PSScriptRoot 'install-uwp-text-box.ps1') `
  -OutputDirectory (Join-Path $work 'store-app')
$apps['Store app'] = $null

if ($Only) {
  foreach ($name in @($apps.Keys | Where-Object { $Only -notcontains $_ })) { $apps.Remove($name) }
}

[AppTyping]::UseInputMethod()
$failures = @()
foreach ($app in $apps.Keys) {
  # The text service of the new program writes down what it saw.
  $trace = Join-Path $work ('trace-' + [guid]::NewGuid().ToString('N') + '.txt')
  $env:FCITX5_TSF_TRACE_PATH = $trace
  $script:box = $null
  $opened = $null
  if ($modern.Contains($app)) {
    # A Store app can only write to its own folder.
    if ($modern[$app] -match '^shell:AppsFolder\\(.+)!') {
      $trace = Join-Path $env:LOCALAPPDATA "Packages\$($Matches[1])\LocalState\trace.txt"
    }
    $opened = Open-ModernApp $modern[$app]
  } else {
    & $apps[$app]
    foreach ($attempt in 1..80) {
      Start-Sleep -Milliseconds 250
      $process = Get-Process | Where-Object { $_.MainWindowTitle.StartsWith('[]') } | Select-Object -First 1
      if ($process) {
        $opened = @{ Window = $process.MainWindowHandle; Box = $null; Id = $process.Id }
        break
      }
    }
  }
  Remove-Item Env:FCITX5_TSF_TRACE_PATH
  if (-not $opened) {
    Write-Host "$app did not open."
    $failures += "$app (did not open)"
    continue
  }
  $window = $opened.Window
  try {
    if (-not [AppTyping]::Focus($window)) { throw "$app did not get the keyboard." }
    if ($opened.Box) { $opened.Box.SetFocus(); $script:box = $opened.Box }
    # A new window needs a moment until the first word converts. An input
    # method that did not load leaves the bare letters.
    $ready = $false
    foreach ($attempt in 1..25) {
      [AppTyping]::TypeKeys('NI')
      Start-Sleep -Milliseconds 200
      [AppTyping]::Tap($space, 40)
      $ready = Wait-Text '你' 800
      [AppTyping]::Tap($escape, 25)
      foreach ($letter in 1..3) { [AppTyping]::Tap($back, 25) }
      if ($ready -and (Wait-Text '' 1000)) { break }
      $ready = $false
      # A first-run dialog may have taken the keyboard. Focus presses Alt, which
      # opens the menu of a window that already has it.
      if (-not [AppTyping]::HasKeyboard($window)) { [AppTyping]::Focus($window) | Out-Null }
    }
    if (-not $ready) { throw "no Chinese; it shows $(Get-Shown), $([AppTyping]::Front()) has the keyboard." }

    $text = ''
    foreach ($step in $steps) {
      if ($step.Type) { [AppTyping]::TypeKeys($step.Type); Start-Sleep -Milliseconds 200 }
      & $step.Keys
      $text += $step.Text
      $passed = Wait-Text $text
      Write-Host "$app, $($step.Name): $(if ($passed) { 'ok' } else {
        "expected [$text], shows $(Get-Shown)" })"
      if (-not $passed) {
        $failures += "$app, $($step.Name)"
        if (Test-Path -LiteralPath $trace) {
          Get-Content -LiteralPath $trace -Tail 70 | ForEach-Object { Write-Host "    $_" }
        }
        break
      }
    }
  } catch {
    Write-Host "$app`: $_"
    if (Test-Path -LiteralPath $trace) {
      Get-Content -LiteralPath $trace -Tail 40 | ForEach-Object { Write-Host "    $_" }
      # Store apps depend on what they may read.
      Select-String -LiteralPath $trace -Pattern 'expected_\w+=(.+)$' |
        ForEach-Object { $_.Matches[0].Groups[1].Value } | Select-Object -Unique |
        ForEach-Object { & icacls.exe $_ | Out-Host; & icacls.exe (Split-Path $_) | Out-Host }
    }
    $failures += "$app ($_)"
  } finally {
    Stop-Process -Id $opened.Id -Force -ErrorAction SilentlyContinue
  }
}
if ($failures) { throw "Typing failed in: $($failures -join '; ')" }
Write-Host 'Typing in real programs passed.'
