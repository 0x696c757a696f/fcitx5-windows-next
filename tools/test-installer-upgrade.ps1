[CmdletBinding()]
param(
  [string] $Version = '0.1.0',
  [string] $Channel = 'stable'
)

# Installs the staged package, starts the input method, then installs the same
# payload again as a newer runtime generation while it runs, with the online
# installer: the installed data matches, so it must not download the data pack. The update must not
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

function Invoke-Setup([string] $Installer, [string] $Log, [string[]] $Extra = @()) {
  $arguments = @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/NOICONS',
                 '/NOCLOSEAPPLICATIONS', '/NORESTARTAPPLICATIONS',
                 "/DIR=$installRoot", "/LOG=$Log") + $Extra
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
  # The download URL points at a release that does not exist, so the update
  # fails if it tries to download the data pack it already has.
  $onlineB = & (Join-Path $PSScriptRoot 'build-online-installer.ps1') -StageRoot $stageB `
    -OutputDirectory $artifactsB -Version $Version -Channel $Channel -Generation $generationB `
    -DownloadBaseUrl 'https://github.com/0x696c757a696f/fcitx5-windows-next/releases/download/v0.0.0-upgrade-smoke'
  $installerB = $onlineB.Installer
  if ((Get-Item -LiteralPath $installerB).Length -ge (Get-Item -LiteralPath $installerA).Length / 2) {
    throw 'The online installer still carries the data files.'
  }

  # The data must be one file on disk, named at the top level and in the
  # current generation.
  function Assert-SharedData([string] $Generation) {
    foreach ($relative in @('lib/libime/zh_CN.lm', 'share/rime-data/default.yaml')) {
      $names = @(& fsutil.exe hardlink list (Join-Path $installRoot "runtime/$Generation/$relative"))
      if ($LASTEXITCODE -ne 0 -or
          @($names | Where-Object { $_ -notmatch '\\runtime\\' }).Count -ne 1) {
        throw "$relative takes disk space twice in generation ${Generation}: $names"
      }
    }
  }

  Invoke-Setup $installerA (Join-Path $work 'install-a.log')
  Assert-SharedData $generationA

  # As on a user's machine: Rime is the default, so the engine loads it at every start.
  $userConfig = Join-Path $env:LOCALAPPDATA 'Fcitx5/config.toml'
  New-Item -ItemType Directory -Force -Path (Split-Path -Parent $userConfig) | Out-Null
  [IO.File]::WriteAllText($userConfig,
    "format_version = 1`n`n[input_methods]`nenabled = [`"pinyin`", `"rime`"]`ndefault = `"rime`"`n",
    [Text.UTF8Encoding]::new($false))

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
  if ($log -notmatch 'Data pack already installed; skipping its download\.') {
    throw 'The online installer did not reuse the installed data.'
  }
  foreach ($relative in @('lib/libime/zh_CN.lm', 'share/rime-data')) {
    if (-not (Test-Path -LiteralPath (Join-Path $installRoot "runtime/$generationB/$relative"))) {
      throw "The new generation has no $relative."
    }
  }

  Assert-SharedData $generationB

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
  # The new generation must serve the configured input method, not Safe Mode: an update that
  # leaves the engine failing to start drops the user to Pinyin with no word of why.
  $enginePrefix = [IO.Path]::GetFullPath(
    (Join-Path $installRoot "runtime/$generationB")).TrimEnd('\') + '\'
  Wait-Until { @(Get-RootProcesses 'fcitx5-engine.exe' | Where-Object {
        $_.ExecutablePath.StartsWith($enginePrefix, [StringComparison]::OrdinalIgnoreCase)
      }).Count -eq 1 } 30000 'The new generation started no engine after the update.'
  Start-Sleep -Seconds 20
  $statePath = Join-Path $env:LOCALAPPDATA 'Fcitx5/launcher-state.v1'
  $launcherState = if (Test-Path -LiteralPath $statePath) {
    (Get-Content -LiteralPath $statePath -Raw) -replace '\s+', ' '
  } else { '' }
  $enginesAfter = @(Get-RootProcesses 'fcitx5-engine.exe')
  Write-Host "after-update engines=$($enginesAfter.Count) launcher-state=[$launcherState]"
  foreach ($engine in $enginesAfter) { Write-Host "  $($engine.ProcessId) $($engine.CommandLine)" }
  if (@($enginesAfter | Where-Object CommandLine -match '--safe-mode').Count -ne 0 -or
      $launcherState -match 'state=(safe-mode|crash-backoff)' -or
      $launcherState -match 'consecutive_startup_crashes=[1-9]') {
    throw "The engine did not start normally after the update: $launcherState"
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
  # The notification about a downloaded update stays on the taskbar for a while.
  # test-installer.ps1 covers when it is shown: nightly builds do not update themselves.
  $reminder = Start-Process -FilePath (Join-Path $installRoot 'bin/fcitx5-config.exe') `
    -ArgumentList '--update-reminder', '99.0.0' -PassThru
  if ($reminder.WaitForExit(5000)) {
    throw "The update notification ended at once with exit code $($reminder.ExitCode)."
  }
  Stop-Process -Id $reminder.Id -Force
  & (Join-Path $PSScriptRoot 'test-app-typing.ps1')
  # Installing the version that runs again (a repair, or an update offered by a
  # copy that was not stopped) moves the running launcher and engine aside.
  # Settings and the TSF DLL accept only the engine in runtime\<generation>\bin,
  # so the copy from pending-delete must not keep serving.
  $logRepeat = Join-Path $work 'install-repeat.log'
  Invoke-Setup $installerB $logRepeat
  $log = Get-Content -LiteralPath $logRepeat -Raw
  if ($log -notmatch 'Moved open file aside: .*\\runtime\\[^\\]+\\bin\\fcitx5-engine\.exe') {
    throw 'The repeated install did not find the engine running.'
  }
  $engineB = [IO.Path]::GetFullPath(
    (Join-Path $installRoot "runtime/$generationB/bin/fcitx5-engine.exe"))
  Wait-Until { @(Get-RootProcesses 'fcitx5-launcher.exe' |
      Where-Object ExecutablePath -eq $launcherB).Count -eq 1 -and
    @(Get-RootProcesses 'fcitx5-engine.exe' |
      Where-Object ExecutablePath -eq $engineB).Count -eq 1 } 30000 `
    'The installed launcher and engine did not take over after the repeated install.'
  foreach ($name in @('fcitx5-launcher.exe', 'fcitx5-engine.exe')) {
    $aside = @(Get-RootProcesses $name | Where-Object ExecutablePath -match '\\pending-delete\\')
    if ($aside.Count -ne 0) { throw "$name still runs from pending-delete after the repeated install." }
  }
  & (Join-Path $PSScriptRoot 'test-app-typing.ps1')
  # Damaged data is replaced from the data pack; /DATAPACK takes a local copy.
  # The input method is stopped first, then must start again from the repair.
  & (Join-Path $installRoot 'bin/fcitx5-control.exe') --shutdown
  if ($LASTEXITCODE -ne 0) { throw 'The updated input method did not answer the shutdown request.' }
  Wait-Until { @(Get-RootProcesses 'fcitx5-launcher.exe').Count -eq 0 } 20000 `
    'The launcher did not exit after the shutdown request.'
  $damaged = Join-Path $installRoot 'lib/libime/zh_CN.lm.predict'
  [IO.File]::WriteAllText($damaged, 'damaged', $utf8)
  Remove-Item -LiteralPath (Join-Path $installRoot 'share/rime-data/default.yaml') -Force
  $logC = Join-Path $work 'install-c.log'
  Invoke-Setup $installerB $logC @("/DATAPACK=$($onlineB.DataPack)")
  $log = Get-Content -LiteralPath $logC -Raw
  if ($log -notmatch 'Using the data pack ' -or $log -notmatch 'Data pack complete\.') {
    throw 'The online installer did not install the local data pack.'
  }
  & (Join-Path $installRoot 'bin/fcitx5-updater.exe') --check-data-pack $installRoot `
    (Join-Path $installRoot 'data-pack.txt')
  if ($LASTEXITCODE -ne 0) { throw 'The data pack did not repair the installed data.' }
  Start-Process -FilePath (Join-Path $installRoot 'bin/fcitx5-launcher.exe') `
    -ArgumentList '--background' | Out-Null
  Wait-Until { @(Get-RootProcesses 'fcitx5-launcher.exe' |
      Where-Object ExecutablePath -eq $launcherB).Count -eq 1 } 20000 `
    'The input method did not start after the data pack repair.'
  # The full installer also updates while programs have data files mapped, as the
  # engine does with its dictionaries: it leaves unchanged files alone and moves
  # changed ones out of the way.
  $unchanged = Join-Path $installRoot 'share/rime-data/zh-moqi.gram'
  $changed = Join-Path $installRoot 'share/rime-data/symbols.yaml'
  [IO.File]::AppendAllText($changed, "# changed`n", $utf8)
  $share = [IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete
  $mapped = foreach ($path in @($unchanged, $changed)) {
    $stream = [IO.File]::Open($path, 'Open', 'Read', $share)
    $mapping = [IO.MemoryMappedFiles.MemoryMappedFile]::CreateFromFile($stream, [NullString]::Value, 0,
      'Read', 'None', $false)
    $mapping.CreateViewAccessor(0, 0, 'Read')
    $mapping
    $stream
  }
  try {
    Invoke-Setup $installerA (Join-Path $work 'install-mapped.log')
  } finally {
    foreach ($item in $mapped) { $item.Dispose() }
  }
  & (Join-Path $installRoot 'bin/fcitx5-updater.exe') --check-data-pack $installRoot `
    (Join-Path $installRoot 'data-pack.txt')
  if ($LASTEXITCODE -ne 0) { throw 'The full installer left changed data behind.' }
  Assert-SharedData $generationA
  Wait-Until { @(Get-RootProcesses 'fcitx5-launcher.exe' |
      Where-Object ExecutablePath -eq $launcherA).Count -eq 1 } 20000 `
    'The input method did not start after the update with mapped data.'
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
