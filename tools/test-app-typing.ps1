[CmdletBinding()]
param(
  # Another Chromium browser to test in place of Edge.
  [string] $Browser = "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe"
)

# Types into real programs through the installed input method, the way a
# keyboard does, and checks every key that ends a composition. Programs bring
# keys to an input method in different ways: Chromium sends only key-down and
# key-up, others ask first. Needs an installed copy that types Chinese by
# default, and a desktop session.

Set-StrictMode -Version Latest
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
  public static void TypeKeys(string letters) { foreach (char letter in letters) Tap(letter, 25); }
  public static bool Focus(IntPtr window) {
    for (int attempt = 0; attempt < 30; attempt++) {
      uint process, thread = GetWindowThreadProcessId(GetForegroundWindow(), out process), own = GetCurrentThreadId();
      if (thread != 0) AttachThreadInput(own, thread, true);
      Send(0x12, false); Send(0x12, true); SetForegroundWindow(window);
      if (thread != 0) AttachThreadInput(own, thread, false);
      Thread.Sleep(100);
      if (GetForegroundWindow() == window) return true;
    }
    return false;
  }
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
Add-Type -AssemblyName PresentationFramework
$window = New-Object Windows.Window
$window.Title = '[]'; $window.Width = 500; $window.Height = 300
$box = New-Object Windows.Controls.TextBox
$window.Content = $box
$box.Add_TextChanged({ $window.Title = '[' + $box.Text + ']' })
$window.Add_ContentRendered({ $window.Activate(); $box.Focus() })
$window.ShowDialog()
'@

$apps = [ordered]@{
  "Chromium ($([IO.Path]::GetFileNameWithoutExtension($Browser)))" = {
    Start-Process $Browser -ArgumentList @(
      "--app=file:///$($page.Replace('\', '/'))", "--user-data-dir=$work\browser", '--no-first-run')
  }
  'WPF text box' = {
    Start-Process powershell -WindowStyle Hidden -ArgumentList @(
      '-NoProfile', '-STA', '-ExecutionPolicy', 'Bypass', '-File', $windowScript)
  }
}
$enter = 0x0D; $escape = 0x1B; $space = 0x20; $leftShift = 0xA0; $rightShift = 0xA1

function Wait-Text([IntPtr] $Window, [string] $Text, [int] $Milliseconds = 4000) {
  $deadline = [DateTime]::UtcNow.AddMilliseconds($Milliseconds)
  do {
    if ([AppTyping]::Title($Window) -ceq "[$Text]") { return $true }
    Start-Sleep -Milliseconds 100
  } while ([DateTime]::UtcNow -lt $deadline)
  $false
}

[AppTyping]::UseInputMethod()
$failures = @()
foreach ($app in $apps.Keys) {
  # The text service of the new program writes down what it saw.
  $trace = Join-Path $work ('trace-' + [guid]::NewGuid().ToString('N') + '.txt')
  $env:FCITX5_TSF_TRACE_PATH = $trace
  & $apps[$app]
  Remove-Item Env:FCITX5_TSF_TRACE_PATH
  $process = $null
  foreach ($attempt in 1..80) {
    Start-Sleep -Milliseconds 250
    $process = Get-Process | Where-Object { $_.MainWindowTitle.StartsWith('[]') } | Select-Object -First 1
    if ($process) { break }
  }
  if (-not $process) { throw "$app did not open." }
  $window = $process.MainWindowHandle
  try {
    if (-not [AppTyping]::Focus($window)) { throw "$app did not get the keyboard." }
    # A new window needs a moment until the first letter composes.
    $ready = $false
    foreach ($attempt in 1..40) {
      [AppTyping]::TypeKeys('N')
      Start-Sleep -Milliseconds 200
      $ready = [AppTyping]::Title($window) -match '^\[n\]\*?$'
      [AppTyping]::Tap($escape, 25)
      if ($ready -and (Wait-Text $window '' 1000)) { break }
      $ready = $false
    }
    if (-not $ready) { throw "$app did not compose; it shows $([AppTyping]::Title($window))." }

    $text = ''
    foreach ($step in @(
        @('Enter', $enter, 40, 'nihao'),
        @('Space', $space, 40, '你好'),
        @('Shift', $leftShift, 60, 'nihao'),
        @('right Shift', $rightShift, 60, 'nihao'),
        @('Shift held for 0.8 s', $leftShift, 800, 'nihao'))) {
      $name, $key, $hold, $commit = $step
      [AppTyping]::TypeKeys('NIHAO')
      Start-Sleep -Milliseconds 200
      [AppTyping]::Tap($key, $hold)
      $text += $commit
      $passed = Wait-Text $window $text
      if ($passed -and $name -like '*Shift*') {
        # English until the next tap, also in a program that is not composing.
        [AppTyping]::TypeKeys('X')
        $text += 'x'
        $passed = Wait-Text $window $text
        [AppTyping]::Tap($leftShift, 60)
      }
      $shown = [AppTyping]::Title($window)
      Write-Host "$app, ${name}: $(if ($passed) { 'ok' } else { "expected [$text], shows $shown" })"
      if (-not $passed) {
        $failures += "$app, $name"
        if (Test-Path -LiteralPath $trace) {
          Get-Content -LiteralPath $trace -Tail 70 | ForEach-Object { Write-Host "    $_" }
        }
        break
      }
    }
  } finally {
    Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
  }
}
if ($failures) { throw "Typing failed in: $($failures -join '; ')" }
Write-Host 'Typing in real programs passed.'
