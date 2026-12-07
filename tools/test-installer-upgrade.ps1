[CmdletBinding()]
param(
  [string] $Version = '0.1.0',
  [string] $Channel = 'stable'
)

# Installs the staged package, starts the input method, then installs the same
# payload again as a newer runtime generation while it runs. The update must not
# need the input method stopped first: open programs are moved aside instead of
# blocking the copy, the old generation's launcher hands over to the new one,
# and the old generation is removed once nothing runs from it.
#
# This changes the machine-wide TSF registration and installs into the per-user
# sign-in entry, so it only runs on disposable CI machines.

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') {
  throw 'test-installer-upgrade.ps1 changes machine-wide registration; it only runs in CI.'
}
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
if (-not ([Security.Principal.WindowsPrincipal]::new($identity)).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator)) {
  throw 'The installer upgrade smoke needs an elevated CI runner.'
}

$repoRoot = [IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot))
$outRoot = [IO.Path]::GetFullPath((Join-Path $repoRoot 'out'))
$artifactSuffix = if ($Channel -eq 'stable') { '' } else { "-$Channel" }
$installerName = "fcitx5-windows-$Version$artifactSuffix-setup.exe"
$installerA = Join-Path $outRoot "package/artifacts/$installerName"
$stage = (Get-Content -LiteralPath (Join-Path $outRoot 'package/current-stage.txt') -Raw).Trim()
foreach ($required in @($installerA, $stage)) {
  if (-not (Test-Path -LiteralPath $required)) { throw "Missing upgrade smoke input: $required" }
}
$generationA = [string](Get-Content -LiteralPath (Join-Path $stage 'current.json') -Raw |
  ConvertFrom-Json).current_generation
$generationB = 'upgrade-smoke'
if ($generationA -eq $generationB) { throw 'Staged generation collides with the smoke generation.' }

$work = Join-Path $outRoot ('installer-upgrade-' + [guid]::NewGuid().ToString('N'))
$installRoot = Join-Path $work 'Fcitx5'
$utf8 = [Text.UTF8Encoding]::new($false)

function Get-RootProcesses([string] $Name) {
  $prefix = [IO.Path]::GetFullPath($installRoot).TrimEnd('\') + '\'
  return @(Get-CimInstance Win32_Process -Filter "Name = '$Name'" |
    Where-Object {
      $_.ExecutablePath -and $_.ExecutablePath.StartsWith(
        $prefix, [StringComparison]::OrdinalIgnoreCase)
    })
}

function Wait-Until([scriptblock] $Condition, [int] $Milliseconds, [string] $Failure) {
  $deadline = [Environment]::TickCount64 + $Milliseconds
  while (-not (& $Condition)) {
    if ([Environment]::TickCount64 -ge $deadline) { throw $Failure }
    Start-Sleep -Milliseconds 200
  }
}

function Invoke-Setup([string] $Installer, [string] $Log) {
  $arguments = @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/NOICONS',
                 '/NOCLOSEAPPLICATIONS', '/NORESTARTAPPLICATIONS',
                 "/DIR=$installRoot", "/LOG=$Log")
  $process = Start-Process -FilePath $Installer -ArgumentList $arguments -PassThru `
    -WindowStyle Hidden
  if (-not $process.WaitForExit(300000)) { throw "$Installer did not finish within 300 seconds." }
  if ($process.ExitCode -ne 0) {
    if (Test-Path -LiteralPath $Log) { Get-Content -LiteralPath $Log | Write-Host }
    throw "$Installer failed with exit code $($process.ExitCode)."
  }
}

New-Item -ItemType Directory -Force -Path $work | Out-Null
$config = $null
try {
  # The same payload, published as a newer generation.
  $stageB = Join-Path $work 'stage-b'
  Copy-Item -LiteralPath $stage -Destination $stageB -Recurse
  Rename-Item -LiteralPath (Join-Path $stageB "runtime/$generationA") -NewName $generationB
  $current = Get-Content -LiteralPath (Join-Path $stageB 'current.json') -Raw | ConvertFrom-Json
  $current.current_generation = $generationB
  [IO.File]::WriteAllText((Join-Path $stageB 'current.json'),
    (($current | ConvertTo-Json -Depth 3) + "`n"), $utf8)
  foreach ($architecture in @('x64', 'x86')) {
    [IO.File]::WriteAllText((Join-Path $stageB "tsf/$architecture/fcitx5-tsf.generation"),
      "$generationB`n", $utf8)
  }
  $artifactsB = Join-Path $work 'artifacts-b'
  New-Item -ItemType Directory -Force -Path $artifactsB | Out-Null
  & (Join-Path $outRoot 'toolchains/inno-7.0.2/ISCC.exe') /Q "/DProductVersion=$Version" `
    "/DReleaseChannel=$Channel" "/DReleaseGeneration=$generationB" "/DStageDir=$stageB" `
    "/DArtifactDir=$artifactsB" (Join-Path $repoRoot 'installer/fcitx5-windows.iss')
  if ($LASTEXITCODE -ne 0) { throw 'The upgrade smoke installer did not build.' }
  $installerB = Join-Path $artifactsB $installerName

  Invoke-Setup $installerA (Join-Path $work 'install-a.log')

  # The sign-in entry starts the top-level launcher, which hands over to the
  # generation copy so nothing long-running holds the top-level bin open.
  Start-Process -FilePath (Join-Path $installRoot 'bin/fcitx5-launcher.exe') `
    -ArgumentList '--background' | Out-Null
  $launcherA = [IO.Path]::GetFullPath(
    (Join-Path $installRoot "runtime/$generationA/bin/fcitx5-launcher.exe"))
  Wait-Until { @(Get-RootProcesses 'fcitx5-launcher.exe' |
      Where-Object ExecutablePath -eq $launcherA).Count -eq 1 } 20000 `
    'The top-level launcher did not hand over to the generation launcher.'
  Start-Sleep -Seconds 2
  $topLevel = @(Get-RootProcesses 'fcitx5-launcher.exe' | Where-Object {
      $_.ExecutablePath -eq [IO.Path]::GetFullPath((Join-Path $installRoot 'bin/fcitx5-launcher.exe'))
    })
  if ($topLevel.Count -ne 0) { throw 'The top-level launcher kept running after the handover.' }

  # Settings stays open across the update, holding a top-level program open.
  $config = Start-Process -FilePath (Join-Path $installRoot 'bin/fcitx5-config.exe') -PassThru
  Start-Sleep -Seconds 3
  if ($config.HasExited) { throw 'Settings did not stay open for the upgrade smoke.' }

  $logB = Join-Path $work 'install-b.log'
  Invoke-Setup $installerB $logB
  $log = Get-Content -LiteralPath $logB -Raw
  if ($log -notmatch 'Moved open file aside: .*\\bin\\fcitx5-config\.exe') {
    throw 'The installer did not move the open Settings program aside.'
  }

  $launcherB = [IO.Path]::GetFullPath(
    (Join-Path $installRoot "runtime/$generationB/bin/fcitx5-launcher.exe"))
  Wait-Until { @(Get-RootProcesses 'fcitx5-launcher.exe' |
      Where-Object ExecutablePath -eq $launcherB).Count -eq 1 } 20000 `
    'The new generation launcher did not start after the update.'
  $oldGenerationPrefix = [IO.Path]::GetFullPath(
    (Join-Path $installRoot "runtime/$generationA")).TrimEnd('\') + '\'
  foreach ($name in @('fcitx5-launcher.exe', 'fcitx5-engine.exe', 'fcitx5-ui.exe')) {
    $old = @(Get-RootProcesses $name | Where-Object {
        $_.ExecutablePath.StartsWith($oldGenerationPrefix, [StringComparison]::OrdinalIgnoreCase)
      })
    if ($old.Count -ne 0) { throw "The old generation still runs $name after the update." }
  }
  if (Test-Path -LiteralPath (Join-Path $installRoot "runtime/$generationA")) {
    throw 'The idle old runtime generation was not removed.'
  }
  $published = (Get-Content -LiteralPath (Join-Path $installRoot 'current.json') -Raw |
    ConvertFrom-Json).current_generation
  if ($published -ne $generationB) { throw "current.json names $published after the update." }
  foreach ($architecture in @('x64', 'x86')) {
    $marker = [IO.File]::ReadAllText(
      (Join-Path $installRoot "tsf/$architecture/fcitx5-tsf.generation")).Trim()
    if ($marker -ne $generationB) { throw "The $architecture TSF DLL still names $marker." }
  }
  if ($config.HasExited) { throw 'The update closed the open Settings program.' }

  # Once Settings closes, the next cleanup removes what was moved aside.
  Stop-Process -Id $config.Id -Force
  $config.WaitForExit(5000) | Out-Null
  & (Join-Path $installRoot 'bin/fcitx5-updater.exe') --cleanup-install $installRoot
  if ($LASTEXITCODE -ne 0) { throw 'The follow-up cleanup failed.' }
  if (Test-Path -LiteralPath (Join-Path $installRoot 'pending-delete')) {
    throw 'Files moved aside were not removed after they were closed.'
  }
  Write-Host "Installer upgraded $generationA to $generationB while the input method was running."
} finally {
  if ($config -and -not $config.HasExited) { Stop-Process -Id $config.Id -Force }
  $control = Join-Path $installRoot 'bin/fcitx5-control.exe'
  if (Test-Path -LiteralPath $control) { & $control --shutdown 2>$null | Out-Null }
  Start-Sleep -Seconds 2
  foreach ($name in @('fcitx5-launcher.exe', 'fcitx5-engine.exe', 'fcitx5-ui.exe',
                      'fcitx5-config.exe')) {
    foreach ($process in Get-RootProcesses $name) {
      try { Stop-Process -Id $process.ProcessId -Force } catch {}
    }
  }
  $uninstaller = Join-Path $installRoot 'unins000.exe'
  if (Test-Path -LiteralPath $uninstaller) {
    $process = Start-Process -FilePath $uninstaller -PassThru -WindowStyle Hidden `
      -ArgumentList @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART')
    $process.WaitForExit(120000) | Out-Null
  }
  $resolved = [IO.Path]::GetFullPath($work)
  if ($resolved.StartsWith($outRoot + '\installer-upgrade-', [StringComparison]::OrdinalIgnoreCase)) {
    Remove-Item -LiteralPath $resolved -Recurse -Force -ErrorAction SilentlyContinue
  }
}
