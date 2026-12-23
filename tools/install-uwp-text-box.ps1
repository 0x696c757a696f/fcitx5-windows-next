[CmdletBinding()]
param([Parameter(Mandatory)] [string] $OutputDirectory)

# Builds the small Store-style app in tools/uwp-text-box, registers it for this
# user and prints the address that opens it. Turns on developer mode, so it only
# runs in CI.

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') {
  throw 'install-uwp-text-box.ps1 turns on developer mode; it only runs in CI.'
}

$source = Join-Path $PSScriptRoot 'uwp-text-box'
New-Item -ItemType Directory -Force -Path $OutputDirectory | Out-Null
$output = (Resolve-Path -LiteralPath $OutputDirectory).Path
Copy-Item -LiteralPath (Join-Path $source 'AppxManifest.xml') -Destination $output
Add-Type -AssemblyName System.Drawing
$logo = New-Object Drawing.Bitmap 150, 150
$logo.Save((Join-Path $output 'logo.png'))
$logo.Dispose()

$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
$studio = & $vswhere -latest -products * -property installationPath `
  -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64
if (-not $studio) { throw 'The Visual Studio C++ tools are required.' }
$build = Join-Path $output 'build.cmd'
Set-Content -LiteralPath $build -Encoding ascii -Value @"
@call "$studio\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
@cd /d "$output" || exit /b 1
@cl /nologo /std:c++20 /EHsc /MT /utf-8 "$source\main.cpp" /Fe:text-box.exe ^
  /link /APPCONTAINER /SUBSYSTEM:WINDOWS WindowsApp.lib
"@
& cmd.exe /d /c $build | Out-Host
if ($LASTEXITCODE -ne 0) { throw 'The Store-style test app did not build.' }

$unlock = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock'
New-Item -Path $unlock -Force | Out-Null
Set-ItemProperty -Path $unlock -Name AllowDevelopmentWithoutDevLicense -Type DWord -Value 1
# The Appx module needs Windows PowerShell.
$register = "Add-AppxPackage -Register '$output\AppxManifest.xml' -ErrorAction Stop; " +
  "(Get-AppxPackage Fcitx5.TextBoxTest).PackageFamilyName"
$family = & powershell.exe -NoProfile -Command $register
if ($LASTEXITCODE -ne 0 -or -not $family) { throw 'The Store-style test app did not register.' }
"shell:AppsFolder\$(@($family)[-1])!App"
