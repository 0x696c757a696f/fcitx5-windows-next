[CmdletBinding()]
param([Parameter(Mandatory)] [string] $OutputPath)

# Links tsf/arm64/fcitx5-tsf.dll, an ARM64X DLL without code of its own: in a
# native process its exports forward to fcitx5-tsf-arm64.dll, in an emulated
# x64 process to fcitx5-tsf-x64.dll, both next to it. Needs the MSVC ARM64
# environment (vcvarsall amd64_arm64).

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ([string]::IsNullOrWhiteSpace($env:VCToolsInstallDir)) {
  throw 'The MSVC ARM64 environment is required to link the ARM64X forwarder.'
}
$tools = Join-Path $env:VCToolsInstallDir 'bin/Hostx64/arm64'
$output = [IO.Path]::GetFullPath($OutputPath)
$work = "$output.build"
New-Item -ItemType Directory -Force -Path $work | Out-Null

$exports = @('DllCanUnloadNow', 'DllGetClassObject', 'DllRegisterServer',
             'DllUnregisterServer', 'Fcitx5TsfCurrentUserProfileStatus')

function Invoke-Tool([string] $Name, [string[]] $Arguments) {
  & (Join-Path $tools $Name) @Arguments
  if ($LASTEXITCODE -ne 0) { throw "$Name failed with exit code $LASTEXITCODE." }
}

Push-Location $work
try {
  [IO.File]::WriteAllText((Join-Path $work 'empty.c'), '')
  foreach ($architecture in @('arm64', 'x64')) {
    $lines = @('EXPORTS') + ($exports | ForEach-Object {
        "  $_ = fcitx5-tsf-$architecture.$_"
      })
    [IO.File]::WriteAllLines((Join-Path $work "$architecture.def"), $lines)
  }
  Invoke-Tool 'cl.exe' @('/nologo', '/c', '/Fo:arm64.obj', 'empty.c')
  Invoke-Tool 'cl.exe' @('/nologo', '/c', '/arm64EC', '/Fo:x64.obj', 'empty.c')
  Invoke-Tool 'lib.exe' @('/nologo', '/machine:arm64', '/def:arm64.def', '/out:arm64.lib')
  Invoke-Tool 'lib.exe' @('/nologo', '/machine:arm64ec', '/def:x64.def', '/out:x64.lib')
  Invoke-Tool 'link.exe' @('/nologo', '/dll', '/noentry', '/Brepro', '/machine:arm64x',
    '/defArm64Native:arm64.def', '/def:x64.def', 'arm64.obj', 'x64.obj', 'arm64.lib', 'x64.lib',
    "/out:$output")
} finally {
  Pop-Location
}
Write-Host "ARM64X forwarder: $output"
