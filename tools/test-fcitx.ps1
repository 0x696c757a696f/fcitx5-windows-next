[CmdletBinding()]
param(
  [ValidateSet('Debug', 'Release')] [string] $Configuration = 'Debug',
  [string] $SourcesRoot,
  [string] $StageRoot,
  # Pipe names carry the channel, so the test client and the engine it tests
  # must be built for the same one: the one of the package being staged.
  [ValidateSet('stable', 'beta', 'nightly')] [string] $Channel = 'stable'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$repoRoot = [IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot))
$stage = if ($StageRoot) { [IO.Path]::GetFullPath($StageRoot) } else {
  Join-Path $repoRoot 'out/stage/fcitx5'
}
$bash = Join-Path $repoRoot 'out/toolchains/msys64/usr/bin/bash.exe'

& (Join-Path $PSScriptRoot 'prepare-fast-toolchain.ps1') -InstallLocal

$cmakeCommand = Get-Command cmake.exe -ErrorAction SilentlyContinue
$cmake = if ($cmakeCommand) { $cmakeCommand.Source } else { $null }
if (-not $cmake) { $cmake = Join-Path $env:ProgramFiles 'CMake/bin/cmake.exe' }

function Get-VcVarsArgument([string] $TargetArchitecture) {
  switch ($TargetArchitecture) {
    'x64' { return 'amd64' }
    'x86' { return 'amd64_x86' }
    default { throw "Unsupported architecture for Visual Studio environment: $TargetArchitecture" }
  }
}

function Compress-MsvcSearchPaths {
  # Each vcvarsall import prepends its directories again. Drop repeats so a
  # process that imports several lanes stays under cmd's line length limit.
  foreach ($name in @('PATH', 'INCLUDE', 'LIB', 'LIBPATH')) {
    $value = [Environment]::GetEnvironmentVariable($name, 'Process')
    if ([string]::IsNullOrEmpty($value)) { continue }
    $seen = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    $kept = foreach ($entry in $value.Split(';')) {
      $trimmed = $entry.Trim()
      if ($trimmed -and $seen.Add($trimmed.TrimEnd('\'))) { $trimmed }
    }
    [Environment]::SetEnvironmentVariable($name, ($kept -join ';'), 'Process')
  }
}

function Import-MsvcEnvironment([string] $TargetArchitecture) {
  $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
  if (-not (Test-Path -LiteralPath $vswhere -PathType Leaf)) {
    throw 'vswhere.exe is required to locate the Visual Studio C++ toolchain.'
  }
  $components = @('Microsoft.VisualStudio.Component.VC.Tools.x86.x64')
  $arguments = @('-latest', '-products', '*')
  foreach ($component in $components) {
    $arguments += @('-requires', $component)
  }
  $arguments += @('-property', 'installationPath')
  $installationPath = (& $vswhere @arguments | Select-Object -First 1)
  if ([string]::IsNullOrWhiteSpace($installationPath)) {
    throw "Visual Studio C++ toolchain missing for $TargetArchitecture."
  }
  $vcvars = Join-Path $installationPath 'VC/Auxiliary/Build/vcvarsall.bat'
  if (-not (Test-Path -LiteralPath $vcvars -PathType Leaf)) {
    throw "vcvarsall.bat not found under Visual Studio installation: $installationPath"
  }
  $vcvarsArgument = Get-VcVarsArgument $TargetArchitecture
  Compress-MsvcSearchPaths
  $command = "`"$vcvars`" $vcvarsArgument >nul && set"
  $environmentLines = & $env:ComSpec /d /s /c $command
  if ($LASTEXITCODE -ne 0) {
    throw "Failed to import Visual Studio environment for $TargetArchitecture using $vcvarsArgument."
  }
  foreach ($line in $environmentLines) {
    $separator = $line.IndexOf('=')
    if ($separator -le 0) { continue }
    [Environment]::SetEnvironmentVariable(
      $line.Substring(0, $separator), $line.Substring($separator + 1), 'Process')
  }
}

foreach ($path in @($bash, $cmake, (Join-Path $stage 'lib/cmake/Fcitx5Core/Fcitx5CoreConfig.cmake'))) {
  if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
    throw "Missing Fcitx test prerequisite: $path. Run tools/bootstrap-fcitx.ps1 first."
  }
}

$bootstrapArguments = @{ VerifyOnly = $true }
if ($SourcesRoot) { $bootstrapArguments['SourcesRoot'] = $SourcesRoot }
if ($StageRoot) { $bootstrapArguments['StageRoot'] = $StageRoot }
& (Join-Path $PSScriptRoot 'bootstrap-fcitx.ps1') @bootstrapArguments
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$repoMsys = '/' + $repoRoot.Substring(0, 1).ToLowerInvariant() +
  $repoRoot.Substring(2).Replace('\', '/')
$stageMsys = '/' + $stage.Substring(0, 1).ToLowerInvariant() +
  $stage.Substring(2).Replace('\', '/')
$previousMsystem = [Environment]::GetEnvironmentVariable('MSYSTEM', 'Process')
$previousChere = [Environment]::GetEnvironmentVariable('CHERE_INVOKING', 'Process')
try {
  [Environment]::SetEnvironmentVariable('MSYSTEM', 'CLANG64', 'Process')
  [Environment]::SetEnvironmentVariable('CHERE_INVOKING', '1', 'Process')
  & $bash -lc "set -e; cmake -S '$repoMsys/native-engine' -B '$repoMsys/out/build/native-engine' -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX='$stageMsys' -DCMAKE_PREFIX_PATH='$stageMsys' -DFCITX_RELEASE_CHANNEL=$Channel; cmake --build '$repoMsys/out/build/native-engine' --parallel; cmake --install '$repoMsys/out/build/native-engine' --strip"
  if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
} finally {
  [Environment]::SetEnvironmentVariable('MSYSTEM', $previousMsystem, 'Process')
  [Environment]::SetEnvironmentVariable('CHERE_INVOKING', $previousChere, 'Process')
}

$testDataParent = [IO.Path]::GetFullPath((Join-Path $repoRoot 'out/test-data'))
$testRoots = @()
$currentPath = Join-Path $stage 'current.json'
$currentGeneration = $null
if (Test-Path -LiteralPath $currentPath -PathType Leaf) {
  $currentGeneration = [string](Get-Content -LiteralPath $currentPath -Raw |
    ConvertFrom-Json).current_generation
}
if ([string]::IsNullOrWhiteSpace($currentGeneration)) {
  $currentGeneration = (git -C $repoRoot rev-parse --short=12 HEAD).Trim().ToLowerInvariant()
}
if ($currentGeneration -notmatch '^[a-z0-9_-]{1,32}$') {
  throw "Invalid engine test release generation: $currentGeneration"
}
$packagedRuntimeRoot = Join-Path $stage (Join-Path 'runtime' $currentGeneration)
$packagedRuntimeEngine = Join-Path $packagedRuntimeRoot 'bin/fcitx5-engine.exe'
$syntheticRuntime = -not (Test-Path -LiteralPath $packagedRuntimeEngine -PathType Leaf)
if ($syntheticRuntime) {
  $syntheticRuntimeBase = Join-Path $testDataParent ('fcitx-runtime-' + [guid]::NewGuid().ToString('N'))
  $testRoots += $syntheticRuntimeBase
  $runtimeRoot = Join-Path $syntheticRuntimeBase (Join-Path 'runtime' $currentGeneration)
  New-Item -ItemType Directory -Force -Path $runtimeRoot | Out-Null
  foreach ($name in @('bin', 'lib', 'share', 'themes', 'data')) {
    $source = Join-Path $stage $name
    if (Test-Path -LiteralPath $source) {
      Copy-Item -LiteralPath $source -Destination $runtimeRoot -Recurse -Force
    }
  }
} else {
  $runtimeRoot = $packagedRuntimeRoot
}
$engine = Join-Path $runtimeRoot 'bin/fcitx5-engine.exe'
if (-not (Test-Path -LiteralPath $engine -PathType Leaf)) {
  throw "Staged real engine missing from runtime/$currentGeneration/bin: $engine"
}
$previousGeneration = [Environment]::GetEnvironmentVariable(
  'FCITX5_RELEASE_GENERATION', 'Process')
$previousNamespace = [Environment]::GetEnvironmentVariable(
  'FCITX5_TEST_NAMESPACE', 'Process')
[Environment]::SetEnvironmentVariable(
  'FCITX5_RELEASE_GENERATION', $currentGeneration, 'Process')

function Invoke-EngineE2e([string] $Build, [string] $EnginePath, [string[]] $Scenario,
  [string] $Client = '') {
  $previousScenarioNamespace = [Environment]::GetEnvironmentVariable(
    'FCITX5_TEST_NAMESPACE', 'Process')
  try {
    $scenarioNamespace = 'engine-e2e-' + [guid]::NewGuid().ToString('N')
    [Environment]::SetEnvironmentVariable(
      'FCITX5_TEST_NAMESPACE', $scenarioNamespace, 'Process')
    $arguments = @($EnginePath) + $Scenario
    if (-not $Client) { $Client = Join-Path $Build "$Configuration/engine_e2e.exe" }
    & $Client @arguments
    if ($LASTEXITCODE -ne 0) { throw "engine_e2e failed with exit code $LASTEXITCODE" }
  } finally {
    [Environment]::SetEnvironmentVariable(
      'FCITX5_TEST_NAMESPACE', $previousScenarioNamespace, 'Process')
  }
}

$previousUserDataRoot = [Environment]::GetEnvironmentVariable('FCITX_USER_DATA_ROOT', 'Process')
$previousLuaMarker = [Environment]::GetEnvironmentVariable('FCITX_LUA_TEST_MARKER', 'Process')
try {
  foreach ($architecture in @('x64', 'x86')) {
    Import-MsvcEnvironment $architecture
    $testDataRoot = Join-Path $testDataParent ('fcitx-engine-' + [guid]::NewGuid().ToString('N'))
    $testRoots += $testDataRoot
    New-Item -ItemType Directory -Path $testDataRoot | Out-Null
    [Environment]::SetEnvironmentVariable('FCITX_USER_DATA_ROOT', $testDataRoot, 'Process')
    $luaExtensionDirectory = Join-Path $testDataRoot 'Fcitx5/lua/imeapi/extensions'
    $luaMarker = Join-Path $testDataRoot 'fcitx5-lua.marker'
    New-Item -ItemType Directory -Force -Path $luaExtensionDirectory | Out-Null
    Copy-Item -LiteralPath (Join-Path $repoRoot 'tests/fixtures/fcitx5-lua/functional.lua') `
      -Destination $luaExtensionDirectory -Force
    [Environment]::SetEnvironmentVariable('FCITX_LUA_TEST_MARKER', $luaMarker, 'Process')
    & $cmake --preset "windows-$architecture-dev" "-DFCITX_RELEASE_CHANNEL=$Channel"
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    $build = Join-Path $repoRoot "out/build/windows-$architecture-dev"
    & $cmake --build $build --config $Configuration --target fcitx5_engine_e2e fcitx5_ui_rustbin
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    $builtUi = Join-Path $build "$Configuration/fcitx5-ui.exe"
    if ($syntheticRuntime) {
      Copy-Item -LiteralPath $builtUi `
        -Destination (Join-Path $runtimeRoot 'bin/fcitx5-ui.exe') -Force
    }
    Write-Host "Running real Fcitx acceptance: $architecture baseline"
    Invoke-EngineE2e $build $engine @()
    Write-Host "Running real Fcitx acceptance: $architecture typing-fuzz"
    Invoke-EngineE2e $build $engine @('--typing-fuzz')
    Write-Host "Running real Fcitx acceptance: $architecture chttrans"
    Invoke-EngineE2e $build $engine @('--chttrans')
    Write-Host "Running real Fcitx acceptance: $architecture safe-mode"
    Invoke-EngineE2e $build $engine @('--safe-mode')
    Write-Host "Running real Fcitx acceptance: $architecture default-switch"
    Invoke-EngineE2e $build $engine @('--default-switch')
    if (-not (Test-Path -LiteralPath $luaMarker -PathType Leaf) -or
        (Get-Content -LiteralPath $luaMarker -Raw) -ne "fcitx5-lua-ok`n") {
      throw "fcitx5-lua did not execute the isolated functional extension for $architecture."
    }
  }
  Write-Host 'Running real Fcitx acceptance: x64 elevated-client'
  & (Join-Path $PSScriptRoot 'test-elevated-client.ps1') -Engine $engine -RuntimeRoot $runtimeRoot `
    -TestClient (Join-Path $repoRoot "out/build/windows-x64-dev/$Configuration/engine_e2e.exe")
  # Settings set to Simplified Chinese: Fcitx's option pages and addon names
  # must follow it, whatever the language of the test machine.
  $i18nTestDataRoot = Join-Path $testDataParent ('fcitx-engine-' + [guid]::NewGuid().ToString('N'))
  $testRoots += $i18nTestDataRoot
  New-Item -ItemType Directory -Force -Path (Join-Path $i18nTestDataRoot 'Fcitx5') | Out-Null
  [Environment]::SetEnvironmentVariable('FCITX_USER_DATA_ROOT', $i18nTestDataRoot, 'Process')
  Set-Content -LiteralPath (Join-Path $i18nTestDataRoot 'Fcitx5/config.toml') -Encoding utf8NoBOM `
    -Value @'
format_version = 1

[ui]
language = "zh-CN"
'@
  $savedLanguageVariables = @{}
  foreach ($name in @('LANGUAGE', 'LC_ALL', 'LC_MESSAGES', 'LANG', 'FCITX_LOCALE')) {
    $savedLanguageVariables[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
    [Environment]::SetEnvironmentVariable($name, [NullString]::Value, 'Process')
  }
  try {
    # The engine answers configuration requests only from Settings, that is
    # fcitx5-config.exe in bin\ above runtime\<generation>. Give the test
    # client that place in a copy of the runtime.
    $i18nRuntimeBase = Join-Path $testDataParent ('fcitx-runtime-' + [guid]::NewGuid().ToString('N'))
    $testRoots += $i18nRuntimeBase
    $i18nRuntimeParent = Join-Path $i18nRuntimeBase 'runtime'
    New-Item -ItemType Directory -Force -Path $i18nRuntimeParent, (Join-Path $i18nRuntimeBase 'bin') |
      Out-Null
    Copy-Item -LiteralPath $runtimeRoot -Destination (Join-Path $i18nRuntimeParent $currentGeneration) `
      -Recurse -Force
    $i18nEngine = Join-Path $i18nRuntimeParent "$currentGeneration/bin/fcitx5-engine.exe"
    $i18nClient = Join-Path $i18nRuntimeBase 'bin/fcitx5-config.exe'
    $x64Build = Join-Path $repoRoot 'out/build/windows-x64-dev'
    Copy-Item -LiteralPath (Join-Path $x64Build "$Configuration/engine_e2e.exe") `
      -Destination $i18nClient -Force
    Write-Host 'Running real Fcitx acceptance: x64 i18n'
    Invoke-EngineE2e $x64Build $i18nEngine @('--i18n') $i18nClient
  } finally {
    foreach ($name in $savedLanguageVariables.Keys) {
      [Environment]::SetEnvironmentVariable($name, $savedLanguageVariables[$name], 'Process')
    }
  }
  # What a new user waits for: the first Rime start with the shipped data and
  # an empty profile compiles the dictionaries. The third timing repeats that
  # first start with the compiled files placed next to the shipped data, which
  # is what shipping them prebuilt would cost.
  $stockRimeBuild = Join-Path $runtimeRoot 'share/rime-data/build'
  $stockRimeBuildExisted = Test-Path -LiteralPath $stockRimeBuild
  $stockTimings = @()
  $stockFiles = @()
  try {
    foreach ($pass in 'first', 'second', 'prebuilt') {
      if ($pass -ne 'second') {
        $stockRoot = Join-Path $testDataParent ('fcitx-engine-' + [guid]::NewGuid().ToString('N'))
        $testRoots += $stockRoot
        New-Item -ItemType Directory -Force -Path (Join-Path $stockRoot 'Fcitx5/rime') | Out-Null
        Set-Content -LiteralPath (Join-Path $stockRoot 'Fcitx5/config.toml') -Encoding utf8NoBOM `
          -Value "format_version = 1`n`n[input_methods]`nenabled = [`"rime`"]`ndefault = `"rime`"`n"
        [Environment]::SetEnvironmentVariable('FCITX_USER_DATA_ROOT', $stockRoot, 'Process')
      }
      $watch = [Diagnostics.Stopwatch]::StartNew()
      & $engine --set-input-method rime
      if ($LASTEXITCODE -ne 0) { throw "Could not start Rime with the shipped data ($pass)." }
      $watch.Stop()
      $stockTimings += "rime-stock-$pass-start-ms=$($watch.ElapsedMilliseconds)"
      if ($pass -eq 'second' -and -not $stockRimeBuildExisted) {
        $stockFiles = @(Get-ChildItem -LiteralPath (Join-Path $stockRoot 'Fcitx5/rime/build') -File)
        New-Item -ItemType Directory -Force -Path $stockRimeBuild | Out-Null
        $stockFiles | Where-Object Extension -eq '.bin' |
          Copy-Item -Destination $stockRimeBuild -Force
      }
    }
  } finally {
    if (-not $stockRimeBuildExisted -and (Test-Path -LiteralPath $stockRimeBuild)) {
      Remove-Item -LiteralPath $stockRimeBuild -Recurse -Force
    }
  }
  Write-Host (($stockTimings -join ' ') + (' rime-stock-build-files={0} rime-stock-build-kib={1}' -f
    $stockFiles.Count, [int](($stockFiles | Measure-Object Length -Sum).Sum / 1024)))
  $stockFiles | Sort-Object Length -Descending | Select-Object -First 8 |
    ForEach-Object { Write-Host ('  {0} {1} KiB' -f $_.Name, [int]($_.Length / 1024)) }

  $rimeTestDataRoot = Join-Path $testDataParent ('fcitx-engine-' + [guid]::NewGuid().ToString('N'))
  $testRoots += $rimeTestDataRoot
  New-Item -ItemType Directory -Path $rimeTestDataRoot | Out-Null
  [Environment]::SetEnvironmentVariable('FCITX_USER_DATA_ROOT', $rimeTestDataRoot, 'Process')
  $luaExtensionDirectory = Join-Path $rimeTestDataRoot 'Fcitx5/lua/imeapi/extensions'
  $rimeUserDirectory = Join-Path $rimeTestDataRoot 'Fcitx5/rime'
  New-Item -ItemType Directory -Force -Path $luaExtensionDirectory, $rimeUserDirectory | Out-Null
  Set-Content -LiteralPath (Join-Path $rimeTestDataRoot 'Fcitx5/config.toml') -Encoding utf8NoBOM `
    -Value @'
format_version = 1

[input_methods]
enabled = ["rime"]
default = "rime"
'@
  Copy-Item -LiteralPath (Join-Path $repoRoot 'tests/fixtures/fcitx5-lua/functional.lua') `
    -Destination $luaExtensionDirectory -Force
  $rimeLuaMarker = Join-Path $rimeTestDataRoot 'fcitx5-lua.marker'
  [Environment]::SetEnvironmentVariable('FCITX_LUA_TEST_MARKER', $rimeLuaMarker, 'Process')
  New-Item -ItemType Directory -Force -Path $rimeUserDirectory | Out-Null
  Get-ChildItem -LiteralPath (Join-Path $repoRoot 'tests/fixtures/rime-lua') -File |
    Copy-Item -Destination $rimeUserDirectory -Force
  # The first start with an empty profile is the one a new user waits for:
  # Rime compiles its dictionaries then. Both timings are printed so the cost
  # of that first deployment stays visible in the log.
  $firstStart = [Diagnostics.Stopwatch]::StartNew()
  & $engine --set-input-method rime
  if ($LASTEXITCODE -ne 0) { throw 'Could not select Rime in the isolated profile.' }
  $firstStart.Stop()
  $secondStart = [Diagnostics.Stopwatch]::StartNew()
  & $engine --set-input-method rime
  if ($LASTEXITCODE -ne 0) { throw 'Could not select Rime on the second start.' }
  $secondStart.Stop()
  $rimeBuild = Join-Path $rimeUserDirectory 'build'
  $rimeBuildFiles = @(Get-ChildItem -LiteralPath $rimeBuild -File -ErrorAction SilentlyContinue)
  Write-Host ('rime-first-start-ms={0} rime-second-start-ms={1} rime-build-files={2} rime-build-kib={3}' -f
    $firstStart.ElapsedMilliseconds, $secondStart.ElapsedMilliseconds, $rimeBuildFiles.Count,
    [int](($rimeBuildFiles | Measure-Object Length -Sum).Sum / 1024))
  $rimeBuildFiles | Sort-Object Length -Descending | Select-Object -First 8 |
    ForEach-Object { Write-Host ('  {0} {1} KiB' -f $_.Name, [int]($_.Length / 1024)) }
  # Rime was built with the build machine's rime-data directory compiled in.
  # Hide it while Rime runs, so the test fails if the engine still reads it
  # instead of the rime-data next to the installed runtime, as on a user's
  # machine.
  $buildRimeData = Join-Path $stage 'share/rime-data'
  $hiddenRimeData = "$buildRimeData.hidden-for-relocation-test"
  $hideBuildRimeData = (Test-Path -LiteralPath $buildRimeData -PathType Container) -and
    -not [IO.Path]::GetFullPath($runtimeRoot).StartsWith(
      [IO.Path]::GetFullPath($buildRimeData), [StringComparison]::OrdinalIgnoreCase)
  if ($hideBuildRimeData) {
    if (-not (Test-Path -LiteralPath (Join-Path $runtimeRoot 'share/rime-data/default.yaml'))) {
      throw 'The runtime under test has no share/rime-data/default.yaml.'
    }
    Rename-Item -LiteralPath $buildRimeData -NewName (Split-Path -Leaf $hiddenRimeData)
  }
  try {
    foreach ($architecture in @('x64', 'x86')) {
      $build = Join-Path $repoRoot "out/build/windows-$architecture-dev"
      Write-Host "Running real Fcitx acceptance: $architecture rime-lua"
      Invoke-EngineE2e $build $engine @('--rime-lua')
    }
    # Choosing the default scheme is a configuration request, so the test client
    # runs as Settings again.
    Write-Host 'Running real Fcitx acceptance: x64 rime-default-schema'
    Invoke-EngineE2e $x64Build $i18nEngine @('--rime-default-schema') $i18nClient
    Write-Host 'Running real Fcitx acceptance: x64 rime-switches'
    Invoke-EngineE2e $x64Build $engine @('--rime-switches')
    # The default loads at startup, the other input method on the first switch;
    # an unused one is released. The idle time is shortened from minutes.
    Write-Host 'Running real Fcitx acceptance: x64 input-method-release'
    $env:FCITX5_TEST_INPUT_METHOD_IDLE_MS = '1000'
    try {
      Invoke-EngineE2e (Join-Path $repoRoot 'out/build/windows-x64-dev') $engine @('--input-method-release')
    } finally {
      Remove-Item Env:FCITX5_TEST_INPUT_METHOD_IDLE_MS
    }
    # Scroll layout: Rime's list has no total, so the engine reads it ahead.
    Set-Content -LiteralPath (Join-Path $rimeTestDataRoot 'Fcitx5/config.toml') -Encoding utf8NoBOM `
      -Value @'
format_version = 1

[input_methods]
enabled = ["rime"]
default = "rime"

[candidate]
layout_type = "scroll"
page_size = 5
'@
    Write-Host 'Running real Fcitx acceptance: x64 rime-scroll'
    Invoke-EngineE2e (Join-Path $repoRoot 'out/build/windows-x64-dev') $engine @('--rime-scroll')
    # A paging layout: Rime sends one page at a time, and the page arrows turn it.
    Set-Content -LiteralPath (Join-Path $rimeTestDataRoot 'Fcitx5/config.toml') -Encoding utf8NoBOM `
      -Value @'
format_version = 1

[input_methods]
enabled = ["rime"]
default = "rime"

[candidate]
layout_type = "stacked"
'@
    Write-Host 'Running real Fcitx acceptance: x64 rime-pages'
    Invoke-EngineE2e (Join-Path $repoRoot 'out/build/windows-x64-dev') $engine @('--rime-pages')
    # The profile's default is Rime, saved by the runs above; Safe Mode loads no Rime.
    Write-Host 'Running real Fcitx acceptance: x64 safe-mode-fallback'
    Invoke-EngineE2e (Join-Path $repoRoot 'out/build/windows-x64-dev') $engine @('--safe-mode-fallback')
  } finally {
    if ($hideBuildRimeData) {
      Rename-Item -LiteralPath $hiddenRimeData -NewName 'rime-data'
    }
  }
  foreach ($required in @('build/lua_probe.schema.yaml', 'build/lua_probe.prism.bin',
      'build/luna_pinyin.table.bin')) {
    if (-not (Test-Path -LiteralPath (Join-Path $rimeUserDirectory $required) -PathType Leaf)) {
      throw "Rime did not deploy required artifact: $required"
    }
  }
  if (-not (Get-ChildItem -LiteralPath $rimeTestDataRoot -Force | Select-Object -First 1)) {
    throw 'Fcitx did not consume FCITX_USER_DATA_ROOT; isolated test data is empty.'
  }
} finally {
  [Environment]::SetEnvironmentVariable(
    'FCITX_USER_DATA_ROOT', $previousUserDataRoot, 'Process')
  [Environment]::SetEnvironmentVariable(
    'FCITX_LUA_TEST_MARKER', $previousLuaMarker, 'Process')
  [Environment]::SetEnvironmentVariable(
    'FCITX5_RELEASE_GENERATION', $previousGeneration, 'Process')
  [Environment]::SetEnvironmentVariable(
    'FCITX5_TEST_NAMESPACE', $previousNamespace, 'Process')
  foreach ($testRoot in $testRoots) {
    $resolvedTestRoot = [IO.Path]::GetFullPath($testRoot)
    $testPrefix = $testDataParent.TrimEnd('\') + '\'
    if (-not $resolvedTestRoot.StartsWith($testPrefix, [StringComparison]::OrdinalIgnoreCase)) {
      throw "Refusing to remove unexpected test data root: $resolvedTestRoot"
    }
    if (Test-Path -LiteralPath $resolvedTestRoot) {
      Remove-Item -LiteralPath $resolvedTestRoot -Recurse -Force
    }
  }
}

Write-Host 'Real Fcitx engine acceptance passed for x64 and x86 clients.'
