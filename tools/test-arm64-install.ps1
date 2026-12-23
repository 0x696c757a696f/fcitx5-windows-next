[CmdletBinding()]
param(
  [Parameter(Mandatory)] [string] $Installer,
  [Parameter(Mandatory)] [string] $TestClient
)

# Installs the package on ARM64 Windows. Native and emulated x64 apps must both
# reach the input method through the one 64-bit registration, and an ARM64
# program must be able to type through the emulated engine.

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') {
  throw 'test-arm64-install.ps1 changes machine-wide registration; it only runs in CI.'
}
$machine = [Runtime.InteropServices.RuntimeInformation]
if ($machine::OSArchitecture -ne 'Arm64' -or $machine::ProcessArchitecture -ne 'Arm64') {
  throw 'This test needs a native ARM64 PowerShell on ARM64 Windows.'
}

$clsid = [guid]'3A21B9E2-4F47-4C36-8BFA-91D7D3B3E901'
$installRoot = Join-Path $env:RUNNER_TEMP 'Fcitx5'
$log = Join-Path $env:RUNNER_TEMP 'arm64-install.log'
$tsf = Join-Path $installRoot 'tsf\arm64'
$registration = "Registry::HKEY_LOCAL_MACHINE\Software\Classes\CLSID\{$clsid}\InprocServer32"

function Invoke-Program([string] $File, [string[]] $Arguments) {
  $process = Start-Process -FilePath $File -ArgumentList $Arguments -PassThru
  if (-not $process.WaitForExit(300000)) { throw "$File did not exit within 300 seconds." }
  if ($process.ExitCode -ne 0) { throw "$File failed with exit code $($process.ExitCode)." }
}

$engineProcess = $null
try {
  Invoke-Program $Installer @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART',
    "/DIR=`"$installRoot`"", "/LOG=`"$log`"")

  # Only the DLL that ran in the emulated x64 register helper, reached through
  # the forwarder, writes this path.
  $registered = (Get-Item -LiteralPath $registration).GetValue('')
  if ($registered -ne (Join-Path $tsf 'fcitx5-tsf.dll')) {
    throw "ARM64 Windows registered $registered."
  }
  Invoke-Program (Join-Path $installRoot 'bin\fcitx5-register.exe') `
    @('--status', '--dll', "`"$tsf\fcitx5-tsf.dll`"")
  Write-Host 'An emulated x64 program loads the x64 DLL through the forwarder.'

  $service = [Activator]::CreateInstance([Type]::GetTypeFromCLSID($clsid, $true))
  $loaded = @([Diagnostics.Process]::GetCurrentProcess().Modules |
    Where-Object { $_.FileName -like "$installRoot\*" } | ForEach-Object ModuleName)
  if ($loaded -notcontains 'fcitx5-tsf-arm64.dll' -or $loaded -contains 'fcitx5-tsf-x64.dll') {
    throw "This ARM64 process loaded: $($loaded -join ', ')"
  }
  [Runtime.InteropServices.Marshal]::FinalReleaseComObject($service) | Out-Null
  Write-Host 'A native ARM64 program loads the ARM64 DLL.'

  $generation = [string](Get-Content -LiteralPath (Join-Path $installRoot 'current.json') -Raw |
    ConvertFrom-Json).current_generation
  $engine = Join-Path $installRoot "runtime\$generation\bin\fcitx5-engine.exe"
  $env:FCITX5_RELEASE_GENERATION = $generation
  $env:FCITX5_TEST_NAMESPACE = 'engine-e2e-arm64'
  $env:FCITX_USER_DATA_ROOT = Join-Path $env:RUNNER_TEMP 'arm64-data'
  New-Item -ItemType Directory -Force -Path $env:FCITX_USER_DATA_ROOT | Out-Null
  $engineProcess = Start-Process -FilePath $engine -PassThru -WindowStyle Hidden
  & $TestClient $engine --running-engine
  if ($LASTEXITCODE -ne 0) { throw 'An ARM64 program could not type through the emulated engine.' }
  Write-Host 'A native ARM64 program types through the emulated engine.'
} catch {
  if (Test-Path -LiteralPath $log) { Get-Content -LiteralPath $log -Tail 60 | Write-Host }
  throw
} finally {
  if ($engineProcess -and -not $engineProcess.HasExited) { $engineProcess.Kill() }
}

$control = Join-Path $installRoot 'bin\fcitx5-control.exe'
& $control --shutdown
Invoke-Program (Join-Path $installRoot 'unins000.exe') @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART')
if (Test-Path -LiteralPath $registration) { throw 'Uninstalling left the registration behind.' }
Write-Host 'ARM64 install, typing and uninstall passed.'
