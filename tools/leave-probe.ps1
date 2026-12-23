param([string] $Label = 'released')
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Threading;
[ComImport, Guid("71c6e74c-0f28-11d8-a82a-00065b84435c"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IProfileMgr {
  [PreserveSig] int ActivateProfile(uint type, ushort lang, ref Guid clsid, ref Guid profile, IntPtr hkl, uint flags);
}
[ComImport, Guid("1F02B6C5-7842-4EE6-8A0B-9A24183A95CA"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IProfiles {
  void a(); void b(); void c(); void d(); void e(); void f(); void g(); void h(); void i(); void j();
  void GetCurrentLanguage(out ushort lang);
  [PreserveSig] int ChangeCurrentLanguage(ushort lang);
}
public static class Probe {
  [StructLayout(LayoutKind.Explicit, Size = 40)] struct INPUT { [FieldOffset(0)] public uint type; [FieldOffset(8)] public ushort vk; [FieldOffset(10)] public ushort scan; [FieldOffset(12)] public uint flags; }
  [DllImport("user32.dll")] static extern uint SendInput(uint n, INPUT[] i, int size);
  [DllImport("user32.dll")] static extern uint MapVirtualKey(uint c, uint t);
  [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll")] static extern bool AttachThreadInput(uint a, uint b, bool on);
  [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
  [DllImport("user32.dll")] static extern IntPtr GetKeyboardLayout(uint t);
  [DllImport("input.dll", CharSet = CharSet.Unicode)] public static extern bool InstallLayoutOrTip(string s, uint f);
  [DllImport("input.dll", CharSet = CharSet.Unicode)] public static extern bool SetDefaultLayoutOrTip(string s, uint f);
  [DllImport("imm32.dll")] static extern IntPtr ImmGetDefaultIMEWnd(IntPtr h);
  public static string Activate() {
    var o = Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("33C53A50-F456-4884-B049-85FD643ECFED")));
    Guid c = new Guid("3a21b9e2-4f47-4c36-8bfa-91d7d3b3e901"), p = new Guid("6c2ac726-7703-4b65-89af-a77e9e0da102");
    int l = ((IProfiles)o).ChangeCurrentLanguage(0x0804);
    int r = ((IProfileMgr)o).ActivateProfile(1, 0x0804, ref c, ref p, IntPtr.Zero, 0x20000000 | 1);
    return l.ToString("x") + " " + r.ToString("x");
  }
  public static void Send(ushort vk, bool up) {
    var i = new INPUT[1]; i[0].type = 1; i[0].vk = vk; i[0].scan = (ushort)MapVirtualKey(vk, 0); i[0].flags = up ? 2u : 0u;
    if (SendInput(1, i, Marshal.SizeOf(typeof(INPUT))) != 1) throw new Exception("SendInput " + Marshal.GetLastWin32Error());
  }
  public static void Tap(ushort vk, int hold) { Send(vk, false); Thread.Sleep(hold); Send(vk, true); Thread.Sleep(90); }
  public static bool Focus(IntPtr h) {
    for (int n = 0; n < 20; n++) {
      uint p; uint t = GetWindowThreadProcessId(GetForegroundWindow(), out p), me = GetCurrentThreadId();
      if (t != 0) AttachThreadInput(me, t, true);
      Send(0x12, false); Send(0x12, true); SetForegroundWindow(h);
      if (t != 0) AttachThreadInput(me, t, false);
      Thread.Sleep(100);
      if (GetForegroundWindow() == h) return true;
    }
    return false;
  }
  public static string Layout(IntPtr h) { uint p; return GetKeyboardLayout(GetWindowThreadProcessId(h, out p)).ToString("x"); }
}
'@
$temp = $env:RUNNER_TEMP
$html = Join-Path $temp 'probe.html'
@'
<!doctype html><meta charset=utf-8><title>probe</title><textarea id=t autofocus style="width:600px;height:200px"></textarea>
<script>const t=document.getElementById('t');let c=0;const s=()=>document.title='['+t.value.replace(/\n/g,'|')+'] composing='+c;
t.addEventListener('compositionstart',()=>{c=1;s()});t.addEventListener('compositionend',()=>{c=0;s()});t.addEventListener('input',s);t.focus();s()</script>
'@ | Set-Content -LiteralPath $html -Encoding utf8
$form = Join-Path $temp 'form.ps1'
@'
param($kind)
if ($kind -eq 'wpf') {
  Add-Type -AssemblyName PresentationFramework
  $w = New-Object Windows.Window; $w.Title='[]'; $w.Width=500; $w.Height=300; $t = New-Object Windows.Controls.TextBox
  $t.AcceptsReturn=$true; $w.Content=$t; $t.Add_TextChanged({ $w.Title = '[' + $t.Text.Replace("`r`n",'|') + ']' }); $w.Add_ContentRendered({ $w.Activate(); $t.Focus() }); $w.ShowDialog()
} else {
  Add-Type -AssemblyName System.Windows.Forms
  $w = New-Object Windows.Forms.Form; $w.Text='[]'; $w.Width=500; $t = New-Object Windows.Forms.TextBox
  $t.Multiline=$true; $t.Dock='Fill'; $w.Controls.Add($t); $t.Add_TextChanged({ $w.Text = '[' + $t.Text.Replace("`r`n",'|') + ']' }); $w.ShowDialog()
}
'@ | Set-Content -LiteralPath $form -Encoding utf8
Write-Host "install tip: $([Probe]::InstallLayoutOrTip('0804:{3A21B9E2-4F47-4C36-8BFA-91D7D3B3E901}{6C2AC726-7703-4B65-89AF-A77E9E0DA102}', 0))"
Write-Host "default tip: $([Probe]::SetDefaultLayoutOrTip('0804:{3A21B9E2-4F47-4C36-8BFA-91D7D3B3E901}{6C2AC726-7703-4B65-89AF-A77E9E0DA102}', 0))"
Write-Host "activate: $([Probe]::Activate())"
$edge = "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe"
$hosts = [ordered]@{
  edge     = { Start-Process $edge @("--app=file:///$($html.Replace('\','/'))", "--user-data-dir=$temp\edge", '--no-first-run') }
  winforms = { Start-Process powershell @('-NoProfile', '-STA', '-ExecutionPolicy', 'Bypass', '-File', $form, 'winforms') -WindowStyle Hidden }
  wpf      = { Start-Process powershell @('-NoProfile', '-STA', '-ExecutionPolicy', 'Bypass', '-File', $form, 'wpf') -WindowStyle Hidden }
}
$cases = [ordered]@{ Enter = 0x0D; Space = 0x20; ShiftL = 0xA0; ShiftR = 0xA1 }
foreach ($name in $hosts.Keys) {
  $trace = Join-Path $temp "trace-$name.txt"
  $env:FCITX5_TSF_TRACE_PATH = $trace
  & $hosts[$name]
  $window = $null
  foreach ($try in 1..60) {
    Start-Sleep -Milliseconds 500
    $window = Get-Process | Where-Object { $_.MainWindowTitle.StartsWith('[') } | Select-Object -First 1
    if ($window) { break }
  }
  if (-not $window) { Write-Host "$name no window"; continue }
  $handle = $window.MainWindowHandle
  Start-Sleep 2
  $focused = [Probe]::Focus($handle)
  Start-Sleep 1
  $module = @($window.Modules | Where-Object ModuleName -like 'fcitx5-tsf*' | ForEach-Object FileName)
  Write-Host "== $Label/$name focus=$focused layout=$([Probe]::Layout($handle)) module=$module"
  $title = { (Get-Process -Id $window.Id).MainWindowTitle }
  foreach ($key in $cases.Keys) {
    foreach ($letter in 'NIHAO'.ToCharArray()) { [Probe]::Tap([uint16][char]$letter, 25) }
    Start-Sleep -Milliseconds 400
    $before = & $title
    if (Test-Path $trace) { Add-Content $trace "---- $key" }
    [Probe]::Tap([uint16]$cases[$key], 70)
    Start-Sleep -Milliseconds 700
    $after = & $title
    Write-Host ("{0,-9} {1,-7} before={2}  after={3}" -f $name, $key, $before, $after)
    # Back to Chinese, and end whatever is left.
    if ($key -like 'Shift*') { [Probe]::Tap([uint16]$cases[$key], 70); Start-Sleep -Milliseconds 300 }
    [Probe]::Tap(0x1B, 30); Start-Sleep -Milliseconds 300
  }
  if (Test-Path $trace) {
    $lines = Get-Content $trace
    Write-Host "trace lines: $($lines.Count)"
    $index = ($lines | Select-String -SimpleMatch '----' | ForEach-Object LineNumber)
    foreach ($at in $index) { $lines[($at - 1)..([math]::Min($at + 22, $lines.Count - 1))] | ForEach-Object { Write-Host "   $_" } }
  }
  Stop-Process -Id $window.Id -Force
}
