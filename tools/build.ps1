[CmdletBinding()]
param(
  [Parameter(Position = 0)]
  [ValidateSet('bootstrap', 'clean', 'dev', 'test', 'package', 'release')]
  [string] $Command = 'dev',

  [ValidateSet('all', 'x64', 'x86', 'arm64')]
  [string] $Architecture = 'all',

  [ValidateSet('Debug', 'Release')]
  [string] $Configuration = 'Debug',

  [string] $Version = '0.1.0',

  [ValidateSet('stable', 'beta', 'nightly')]
  [string] $Channel = 'stable',

  # Release-configuration Rust binaries without LTO and with 16 codegen units:
  # a cold Release build takes about half the time and a rebuild after a
  # one-file change drops from about 100 s to under 20 s, while the binaries
  # grow 1-10 %. For local iteration and the PR gate only; shipping builds
  # (package, release) always keep the fat-LTO profile from Cargo.toml.
  [switch] $FastRelease
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$repoRoot = [System.IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot))
$minimumCMake = [version]'3.29.0'
$buildTempRoot = Join-Path $repoRoot 'out/tmp'

function Invoke-Native {
  param(
    [Parameter(Mandatory)] [string] $Executable,
    [Parameter(Mandatory)] [string[]] $Arguments
  )

  # Some desktop hosts provide both `Path` and `PATH` in the native process
  # environment. MSBuild's .NET Framework task runner treats those names as
  # equal and aborts before invoking CL.exe. Rebuild a case-insensitive child
  # environment for every release-critical native process instead of mutating
  # the caller's environment or relying on a machine-specific shell state.
  $environment = [System.Collections.Generic.Dictionary[string, string]]::new(
    [System.StringComparer]::OrdinalIgnoreCase)
  foreach ($entry in [Environment]::GetEnvironmentVariables().GetEnumerator()) {
    $environment[[string] $entry.Key] = [string] $entry.Value
  }

  $startInfo = [System.Diagnostics.ProcessStartInfo]::new()
  $startInfo.FileName = $Executable
  $startInfo.UseShellExecute = $false
  $startInfo.WorkingDirectory = (Get-Location).Path
  $startInfo.Environment.Clear()
  foreach ($entry in $environment.GetEnumerator()) {
    $startInfo.Environment[$entry.Key] = $entry.Value
  }
  foreach ($argument in $Arguments) {
    $startInfo.ArgumentList.Add($argument)
  }
  $captureNativeOutput = $env:GITHUB_ACTIONS -eq 'true'
  $stdoutPath = $null
  $stderrPath = $null
  if ($captureNativeOutput) {
    New-Item -ItemType Directory -Force -Path $buildTempRoot | Out-Null
    $stamp = [System.Guid]::NewGuid().ToString('N')
    $stdoutPath = Join-Path $buildTempRoot "native-$stamp.out.log"
    $stderrPath = Join-Path $buildTempRoot "native-$stamp.err.log"
    $startInfo.RedirectStandardOutput = $true
    $startInfo.RedirectStandardError = $true
  }
  $process = [System.Diagnostics.Process]::Start($startInfo)
  if ($captureNativeOutput) {
    $stdoutTask = $process.StandardOutput.ReadToEndAsync()
    $stderrTask = $process.StandardError.ReadToEndAsync()
  }
  $process.WaitForExit()
  if ($captureNativeOutput) {
    $stdoutTask.Wait()
    $stderrTask.Wait()
    [System.IO.File]::WriteAllText($stdoutPath, $stdoutTask.Result, [System.Text.Encoding]::UTF8)
    [System.IO.File]::WriteAllText($stderrPath, $stderrTask.Result, [System.Text.Encoding]::UTF8)
    if (-not [string]::IsNullOrWhiteSpace($stdoutTask.Result)) {
      Write-Host $stdoutTask.Result
    }
    if (-not [string]::IsNullOrWhiteSpace($stderrTask.Result)) {
      Write-Host $stderrTask.Result
    }
  }
  if ($process.ExitCode -ne 0) {
    if ($captureNativeOutput) {
      $allLines = @()
      foreach ($path in @($stdoutPath, $stderrPath)) {
        if ($path -and (Test-Path -LiteralPath $path -PathType Leaf)) {
          $allLines += Get-Content -LiteralPath $path -Encoding UTF8
        }
      }
      $errorPattern =
        '(FAILED:|(^|\s)error:|fatal error|LINK : fatal|LNK\d{4}|lld-link: error|' +
        'clang-cl: error|ninja: error|ninja: build stopped|undefined symbol|' +
        'unresolved external|cannot open file|(^|\s)C\d{4}:|MSB\d+:|error\[E\d+\])'
      $errorLines = @($allLines | Where-Object { $_ -match $errorPattern } | Select-Object -First 120)
      if ($errorLines.Count -ne 0) {
        $message = ($errorLines -join "`n").Replace('%', '%25').Replace("`r", '%0D').Replace("`n", '%0A')
        Write-Host "::error title=Native command failed errors::$message"
      }
      $tail = @($allLines | Select-Object -Last 120)
      if ($tail.Count -ne 0) {
        $message = ($tail -join "`n").Replace('%', '%25').Replace("`r", '%0D').Replace("`n", '%0A')
        Write-Host "::error title=Native command failed tail::$message"
      }
    }
    throw "Command failed ($($process.ExitCode)): $Executable $($Arguments -join ' ')"
  }
}

function Get-CMakeCommand {
  $commandInfo = Get-Command cmake -ErrorAction SilentlyContinue
  $cmakePath = if ($commandInfo) { $commandInfo.Source } else { $null }
  if (-not $cmakePath) {
    $standardPath = Join-Path $env:ProgramFiles 'CMake/bin/cmake.exe'
    if (Test-Path -LiteralPath $standardPath -PathType Leaf) {
      $cmakePath = $standardPath
    }
  }
  if (-not $cmakePath) {
    throw 'CMake 3.28+ is required. Install Visual Studio 2022 C++ tools with CMake support.'
  }

  $firstLine = (& $cmakePath --version | Select-Object -First 1)
  if ($firstLine -notmatch 'cmake version (?<version>\d+\.\d+\.\d+)') {
    throw "Unable to determine CMake version from: $firstLine"
  }

  $actualVersion = [version]$Matches.version
  if ($actualVersion -lt $minimumCMake) {
    throw "CMake $minimumCMake or newer is required; found $actualVersion."
  }

  return $cmakePath
}

function Get-Architectures {
  switch ($Architecture) {
    'x64' { return @('x64') }
    'x86' { return @('x86') }
    'arm64' { return @('arm64') }
    default { return @('x64', 'x86') }
  }
}

function Get-PresetName([string] $TargetArchitecture) {
  if ($Command -eq 'package' -and $Configuration -eq 'Release') {
    return "windows-$TargetArchitecture-release"
  }
  return "windows-$TargetArchitecture-dev"
}

function Get-BuildDirectory([string] $TargetArchitecture) {
  return Join-Path $repoRoot "out/build/$(Get-PresetName $TargetArchitecture)"
}

function Reset-BuildDirectoryIfToolchainChanged([string] $TargetArchitecture) {
  $buildDirectory = [System.IO.Path]::GetFullPath((Get-BuildDirectory $TargetArchitecture))
  $allowedRoot = [System.IO.Path]::GetFullPath((Join-Path $repoRoot 'out/build'))
  $allowedPrefix = $allowedRoot.TrimEnd([System.IO.Path]::DirectorySeparatorChar) +
    [System.IO.Path]::DirectorySeparatorChar
  if (-not $buildDirectory.StartsWith($allowedPrefix, [System.StringComparison]::OrdinalIgnoreCase)) {
    throw "Refusing to inspect unexpected build directory: $buildDirectory"
  }

  $cachePath = Join-Path $buildDirectory 'CMakeCache.txt'
  if (-not (Test-Path -LiteralPath $cachePath -PathType Leaf)) { return }

  $cacheLines = [System.IO.File]::ReadAllLines($cachePath)
  $generator = $cacheLines |
    Where-Object { $_ -like 'CMAKE_GENERATOR:INTERNAL=*' } |
    Select-Object -First 1
  $targetTriple = switch ($TargetArchitecture) {
    'x64' { 'x86_64-pc-windows-msvc' }
    'x86' { 'i686-pc-windows-msvc' }
    'arm64' { 'aarch64-pc-windows-msvc' }
    default { throw "Unsupported architecture for compiler target: $TargetArchitecture" }
  }
  $targetFlag = "--target=$targetTriple"
  $cFlags = $cacheLines | Where-Object { $_ -like 'CMAKE_C_FLAGS:STRING=*' } | Select-Object -First 1
  $cxxFlags = $cacheLines | Where-Object { $_ -like 'CMAKE_CXX_FLAGS:STRING=*' } | Select-Object -First 1
  if ($generator -ne 'CMAKE_GENERATOR:INTERNAL=Ninja Multi-Config' -or
      $cFlags -notlike "*$targetFlag*" -or $cxxFlags -notlike "*$targetFlag*") {
    Write-Host "Removing stale build directory with incompatible generator or compiler target: $buildDirectory"
    Remove-Item -LiteralPath $buildDirectory -Recurse -Force
  }
}

function Get-VsWherePath {
  $path = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
  if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
    throw 'vswhere.exe is required to locate the Visual Studio C++ toolchain.'
  }
  return $path
}

function Get-VcVarsArgument([string] $TargetArchitecture) {
  switch ($TargetArchitecture) {
    'x64' { return 'amd64' }
    'x86' { return 'amd64_x86' }
    'arm64' { return 'amd64_arm64' }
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
  $vswhere = Get-VsWherePath
  $requires = @('Microsoft.VisualStudio.Component.VC.Tools.x86.x64')
  if ($TargetArchitecture -eq 'arm64') {
    $requires += 'Microsoft.VisualStudio.Component.VC.Tools.ARM64'
  }

  $vswhereArguments = @('-latest', '-products', '*')
  foreach ($component in $requires) {
    $vswhereArguments += @('-requires', $component)
  }
  $vswhereArguments += @('-property', 'installationPath')

  $installationPath = (& $vswhere @vswhereArguments | Select-Object -First 1)
  if ([string]::IsNullOrWhiteSpace($installationPath)) {
    throw "Visual Studio C++ toolchain missing for $TargetArchitecture. Install components: $($requires -join ', ')."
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
    if ($separator -le 0) {
      continue
    }
    $name = $line.Substring(0, $separator)
    $value = $line.Substring($separator + 1)
    [Environment]::SetEnvironmentVariable($name, $value, 'Process')
  }
}

function Assert-FastWindowsToolchain {
  foreach ($tool in @('ninja', 'clang-cl', 'lld-link')) {
    if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) {
      throw "Default build requires $tool on PATH. Import Visual Studio C++ environment and install repo-local clang-cl/lld-link/Ninja via tools/prepare-fast-toolchain.ps1 -InstallLocal."
    }
  }
}

function Invoke-ConfigureAndBuild([string] $TargetArchitecture, [bool] $Analyze,
    [string[]] $Targets = @()) {
  Import-MsvcEnvironment $TargetArchitecture
  Assert-FastWindowsToolchain
  Reset-BuildDirectoryIfToolchainChanged $TargetArchitecture
  & (Join-Path $PSScriptRoot 'prepare-wtl.ps1')
  & (Join-Path $PSScriptRoot 'prepare-package-dependencies.ps1')
  $cmake = Get-CMakeCommand
  $preset = Get-PresetName $TargetArchitecture
  $analyzeValue = if ($Analyze) { 'ON' } else { 'OFF' }
  # Every binary reports this version and channel; Control reads the plugin
  # repository of exactly that release, so a package must never keep the defaults.
  $configureArguments = @('--preset', $preset, "-DFCITX_ENABLE_MSVC_ANALYZE=$analyzeValue",
                          "-DFCITX_PRODUCT_VERSION=$Version", "-DFCITX_RELEASE_CHANNEL=$Channel")
  if ($env:FCITX_ENABLE_SCCACHE -eq '1') {
    $sccacheCommand = Get-Command sccache -ErrorAction SilentlyContinue
    if (-not $sccacheCommand) {
      throw 'FCITX_ENABLE_SCCACHE=1 requires sccache on PATH.'
    }
    $sccachePath = [System.IO.Path]::GetFullPath($sccacheCommand.Source)
    if ([string]::IsNullOrWhiteSpace($env:SCCACHE_IGNORE_SERVER_IO_ERROR)) {
      $env:SCCACHE_IGNORE_SERVER_IO_ERROR = '1'
    }
    $configureArguments += @(
      "-DCMAKE_C_COMPILER_LAUNCHER=$sccachePath",
      "-DCMAKE_CXX_COMPILER_LAUNCHER=$sccachePath"
    )
  }
  Invoke-Native $cmake $configureArguments
  # Keep MSVC child-process pressure bounded. Unbounded --parallel can fail
  # nondeterministically with D8040 on constrained runners.
  $buildParallel = 4
  if (-not [string]::IsNullOrWhiteSpace($env:FCITX_CMAKE_BUILD_PARALLEL)) {
    if (-not [int]::TryParse($env:FCITX_CMAKE_BUILD_PARALLEL, [ref] $buildParallel) -or
        $buildParallel -lt 1 -or $buildParallel -gt 64) {
      throw 'FCITX_CMAKE_BUILD_PARALLEL must be an integer from 1 through 64.'
    }
  }
  $buildArguments = @('--build', (Get-BuildDirectory $TargetArchitecture), '--config',
                      $Configuration, '--parallel', ([string] $buildParallel))
  if ($Targets.Count -gt 0) { $buildArguments += @('--target') + $Targets }
  Invoke-Native $cmake $buildArguments
}

function Invoke-Tests([string] $TargetArchitecture) {
  $ctestInfo = Get-Command ctest -ErrorAction SilentlyContinue
  $ctestPath = if ($ctestInfo) { $ctestInfo.Source } else { $null }
  if (-not $ctestPath) {
    $ctestPath = Join-Path (Split-Path -Parent (Get-CMakeCommand)) 'ctest.exe'
  }
  if (-not (Test-Path -LiteralPath $ctestPath -PathType Leaf)) {
    throw 'CTest is required and should be installed with CMake.'
  }
  Invoke-Native $ctestPath @(
    '--test-dir', (Get-BuildDirectory $TargetArchitecture),
    '-C', $Configuration,
    '--output-on-failure'
  )
}

function Connect-WorktreeToolchains {
  # huacnlee/cargo (see prepare-rust.ps1) keeps build units in
  # CARGO_HOME/targets, so a linked worktree only reuses the builds of the
  # others when it uses the same pinned toolchains. A new linked worktree
  # links out/toolchains to the main checkout's instead of downloading them.
  if ($env:FCITX_SHARED_CARGO -eq '0' -or $env:CI -eq 'true' -or $env:GITHUB_ACTIONS -eq 'true') {
    return
  }
  $toolchains = Join-Path $repoRoot 'out/toolchains'
  if (Test-Path -LiteralPath $toolchains) {
    return
  }
  $git = Get-Command git -ErrorAction SilentlyContinue
  if (-not $git) {
    return
  }
  $gitDir = & $git.Source -C $repoRoot rev-parse --path-format=absolute --git-dir 2>$null
  if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($gitDir)) {
    return
  }
  $commonDir = & $git.Source -C $repoRoot rev-parse --path-format=absolute --git-common-dir 2>$null
  if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($commonDir)) {
    return
  }
  $gitDir = [System.IO.Path]::GetFullPath($gitDir)
  $commonDir = [System.IO.Path]::GetFullPath($commonDir)
  if ($gitDir -eq $commonDir -or [System.IO.Path]::GetFileName($commonDir) -ne '.git') {
    return
  }
  $mainToolchains = Join-Path (Split-Path -Parent $commonDir) 'out/toolchains'
  if (-not (Test-Path -LiteralPath $mainToolchains -PathType Container)) {
    return
  }
  New-Item -ItemType Directory -Force -Path (Join-Path $repoRoot 'out') | Out-Null
  New-Item -ItemType Junction -Path $toolchains -Target $mainToolchains | Out-Null
  Write-Host "Linked worktree: using the toolchains of $mainToolchains"
}

function Remove-BuildOutput {
  $outputPath = [System.IO.Path]::GetFullPath((Join-Path $repoRoot 'out'))
  $rootPrefix = $repoRoot.TrimEnd([System.IO.Path]::DirectorySeparatorChar) +
    [System.IO.Path]::DirectorySeparatorChar
  if (-not $outputPath.StartsWith($rootPrefix, [System.StringComparison]::OrdinalIgnoreCase) -or
      [System.IO.Path]::GetFileName($outputPath) -ne 'out') {
    throw "Refusing to clean unexpected path: $outputPath"
  }
  if (Test-Path -LiteralPath $outputPath) {
    # A linked worktree's out/toolchains may be a junction to the main
    # checkout's toolchains: remove the link itself, never its target.
    $toolchains = Get-Item -LiteralPath (Join-Path $outputPath 'toolchains') -Force -ErrorAction SilentlyContinue
    if ($toolchains -and $toolchains.Attributes.HasFlag([System.IO.FileAttributes]::ReparsePoint)) {
      [System.IO.Directory]::Delete($toolchains.FullName, $false)
    }
    Remove-Item -LiteralPath $outputPath -Recurse -Force
  }
  Write-Host "Clean output: $outputPath"
  # huacnlee/cargo writes final artifacts here; its build units in
  # CARGO_HOME/targets trim themselves.
  $cargoTargetPath = Join-Path $repoRoot 'target'
  if (Test-Path -LiteralPath $cargoTargetPath) {
    Remove-Item -LiteralPath $cargoTargetPath -Recurse -Force
    Write-Host "Clean output: $cargoTargetPath"
  }
}

Push-Location $repoRoot
try {
  # Keep compiler, linker and packaging scratch files on the workspace drive.
  # This is especially important on development machines with a small system disk.
  if ($Command -ne 'clean') {
    Connect-WorktreeToolchains
  }
  New-Item -ItemType Directory -Force -Path $buildTempRoot | Out-Null
  $env:TEMP = $buildTempRoot
  $env:TMP = $buildTempRoot
  $env:RUSTUP_HOME = Join-Path $repoRoot 'out/toolchains/rust/rustup-home'
  $env:CARGO_HOME = Join-Path $repoRoot 'out/toolchains/rust/cargo-home'
  $env:RUSTUP_INIT_SKIP_PATH_CHECK = 'yes'
  $env:RUSTUP_IO_THREADS = '1'
  & (Join-Path $PSScriptRoot 'prepare-fast-toolchain.ps1') -InstallLocal
  & (Join-Path $PSScriptRoot 'configure-ci-cache.ps1')
  & (Join-Path $PSScriptRoot 'prepare-rust.ps1')
  $rustToolchainBin = Join-Path $env:RUSTUP_HOME 'toolchains/1.101.0-x86_64-pc-windows-msvc/bin'
  $env:PATH = "$rustToolchainBin;$env:PATH"
  if ($Command -in @('package', 'release')) {
    if ($FastRelease) {
      throw "-FastRelease is not allowed for '$Command': shipping builds use the fat-LTO release profile."
    }
    foreach ($name in @('CARGO_PROFILE_RELEASE_LTO', 'CARGO_PROFILE_RELEASE_CODEGEN_UNITS')) {
      if (-not [string]::IsNullOrEmpty([Environment]::GetEnvironmentVariable($name))) {
        throw "$name is set; '$Command' must build with the release profile from Cargo.toml."
      }
    }
  } elseif ($FastRelease) {
    $env:CARGO_PROFILE_RELEASE_LTO = 'false'
    $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '16'
    Write-Host 'Rust release profile: no LTO, 16 codegen units (-FastRelease, not for shipping)'
  }
  switch ($Command) {
    'bootstrap' {
      $cmake = Get-CMakeCommand
      Write-Host "Repository: $repoRoot"
      Invoke-Native $cmake @('--version')
      & (Join-Path $PSScriptRoot 'prepare-wtl.ps1')
      & (Join-Path $PSScriptRoot 'prepare-package-dependencies.ps1')
      Write-Host 'Bootstrap check passed.'
    }
    'clean' {
      Remove-BuildOutput
    }
    'dev' {
      foreach ($targetArchitecture in Get-Architectures) {
        Invoke-ConfigureAndBuild $targetArchitecture $false
      }
    }
    'test' {
      foreach ($targetArchitecture in Get-Architectures) {
        Invoke-ConfigureAndBuild $targetArchitecture $true
        Invoke-Tests $targetArchitecture
        & (Join-Path $PSScriptRoot 'check-runtime-security.ps1') `
          -Architecture $targetArchitecture -Configuration $Configuration
      }
      & (Join-Path $PSScriptRoot 'check-secrets.ps1') -SelfTest
      & (Join-Path $PSScriptRoot 'check-secrets.ps1')
      & (Join-Path $PSScriptRoot 'check-licenses.ps1') -SelfTest
      & (Join-Path $PSScriptRoot 'check-licenses.ps1')
      & (Join-Path $PSScriptRoot 'check-dependencies.ps1')
      & (Join-Path $PSScriptRoot 'check-locales.ps1')
      & (Join-Path $PSScriptRoot 'check-text-format.ps1')
      & (Join-Path $PSScriptRoot 'check-cpp-format.ps1')
      & (Join-Path $PSScriptRoot 'test-signing-credential-policy.ps1')
      Write-Host 'All build, test, and policy checks passed.'
    }
    'package' {
      if ($Architecture -ne 'all' -or $Configuration -ne 'Release') {
        throw 'Package requires -Architecture all -Configuration Release.'
      }
      # ARM64 Windows runs the x64 programs; only the DLL that apps load has to
      # exist for ARM64 too. The test client types through it on a real device.
      Invoke-ConfigureAndBuild 'arm64' $false @('fcitx5_tsf', 'fcitx5_engine_e2e')
      & (Join-Path $PSScriptRoot 'build-arm64-forwarder.ps1') `
        -OutputPath (Join-Path (Get-BuildDirectory 'arm64') 'Release/fcitx5-tsf-forwarder.dll')
      foreach ($targetArchitecture in Get-Architectures) {
        Invoke-ConfigureAndBuild $targetArchitecture $true
        # Bootstrap is a package input, not an ALL target. Build it explicitly
        # in both architecture lanes so staging never consumes an older copy.
        Invoke-Native (Get-CMakeCommand) @('--build', (Get-BuildDirectory $targetArchitecture),
                                           '--config', $Configuration, '--target',
                                           'fcitx5_bootstrap')
        # The Rust register CLI is a release-stage input but intentionally is
        # not an ALL target for ordinary development builds. Build it here,
        # before the PE audit and staging consume it, without widening dev.
        Invoke-Native (Get-CMakeCommand) @('--build', (Get-BuildDirectory $targetArchitecture),
                                           '--config', $Configuration, '--target',
                                           'fcitx5_register')
        Invoke-Tests $targetArchitecture
        & (Join-Path $PSScriptRoot 'check-runtime-security.ps1') `
          -Architecture $targetArchitecture -Configuration $Configuration
      }
      & (Join-Path $PSScriptRoot 'test-fcitx.ps1') -Configuration Release -Channel $Channel `
        -SourcesRoot (Join-Path $repoRoot 'out/official-rebaseline-sources') `
        -StageRoot (Join-Path $repoRoot 'out/official-rebaseline-stage')
      if ($LASTEXITCODE -ne 0) { throw "Real Fcitx acceptance failed with exit code $LASTEXITCODE." }
      & (Join-Path $PSScriptRoot 'check-secrets.ps1')
      & (Join-Path $PSScriptRoot 'check-licenses.ps1')
      & (Join-Path $PSScriptRoot 'check-dependencies.ps1')
      & (Join-Path $PSScriptRoot 'check-locales.ps1')
      & (Join-Path $PSScriptRoot 'check-text-format.ps1')
      & (Join-Path $PSScriptRoot 'check-cpp-format.ps1')
      & (Join-Path $PSScriptRoot 'test-signing-credential-policy.ps1')
      & (Join-Path $PSScriptRoot 'stage-package.ps1') -Version $Version -Channel $Channel
      & (Join-Path $PSScriptRoot 'test-portable.ps1') -Version $Version -Channel $Channel
      Write-Host 'Package gate passed using the tested Release artifacts.'
    }
    'release' {
      foreach ($name in @('FCITX_RELEASE_VERSION', 'FCITX_RELEASE_CERT_THUMBPRINT',
                           'FCITX_RELEASE_TRUSTED_KEYRING', 'FCITX_RELEASE_PQC_SIGNING_KEY',
                           'FCITX_RELEASE_PLUGIN_SEQUENCE')) {
        if ([string]::IsNullOrWhiteSpace([Environment]::GetEnvironmentVariable($name))) {
          throw "Release requires environment variable $name. Run package first; release never rebuilds."
        }
      }
      $channel = [Environment]::GetEnvironmentVariable('FCITX_RELEASE_CHANNEL')
      if ([string]::IsNullOrWhiteSpace($channel)) { $channel = 'stable' }
      & (Join-Path $PSScriptRoot 'release.ps1') `
        -Version $env:FCITX_RELEASE_VERSION -Channel $channel `
        -CertificateThumbprint $env:FCITX_RELEASE_CERT_THUMBPRINT `
        -TrustedKeyring $env:FCITX_RELEASE_TRUSTED_KEYRING `
        -PluginSigningKey $env:FCITX_RELEASE_PQC_SIGNING_KEY `
        -PluginReleaseSequence $env:FCITX_RELEASE_PLUGIN_SEQUENCE
      if ($LASTEXITCODE -ne 0) { throw 'Release gate failed.' }
    }
  }
} finally {
  Pop-Location
}
