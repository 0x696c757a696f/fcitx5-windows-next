[CmdletBinding()]
param(
  [string] $Version = '0.1.0',
  [ValidateSet('stable', 'beta', 'nightly')]
  [string] $Channel = 'stable',
  [string] $Generation = '',
  [switch] $SkipInstaller
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$repoRoot = [IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot))
$outRoot = [IO.Path]::GetFullPath((Join-Path $repoRoot 'out/package'))
$core = Join-Path $repoRoot 'out/stage/fcitx5'
$x64 = Join-Path $repoRoot 'out/build/windows-x64-release/Release'
$x86 = Join-Path $repoRoot 'out/build/windows-x86-release/Release'
$arm64 = Join-Path $repoRoot 'out/build/windows-arm64-release/Release'
$bootstrap = Join-Path $x64 'fcitx5-bootstrap.exe'
$approvedIcon = Join-Path $repoRoot 'resources/icons/fcitx5.ico'
$work = Join-Path $outRoot ('stage-' + [guid]::NewGuid().ToString('N'))
$root = Join-Path $work 'Fcitx5'
$artifacts = Join-Path $outRoot 'artifacts'
$sourceCommit = (git -C $repoRoot rev-parse HEAD).Trim()
if ([string]::IsNullOrWhiteSpace($Generation)) {
  $Generation = (git -C $repoRoot rev-parse --short=12 HEAD).Trim().ToLowerInvariant()
}
if ($Generation -notmatch '^[a-z0-9_-]{1,32}$') {
  throw "Invalid release generation '$Generation'. Use 1-32 chars: lowercase letters, digits, '_' or '-'."
}

$required = @(
  (Join-Path $core 'bin/fcitx5-engine.exe'),
  (Join-Path $x64 'fcitx5-config.exe'), (Join-Path $x64 'fcitx5-control.exe'),
  (Join-Path $x64 'fcitx5-launcher.exe'), (Join-Path $x64 'fcitx5-ui.exe'),
  (Join-Path $x64 'fcitx5-package.exe'), (Join-Path $x64 'fcitx5-downloader.exe'),
  (Join-Path $x64 'fcitx5-deployer.exe'),
  (Join-Path $x64 'fcitx5-updater.exe'),
  $bootstrap,
  (Join-Path $x64 'fcitx5-release-pqc-signer.exe'),
  (Join-Path $x64 'fcitx5-register.exe'), (Join-Path $x64 'fcitx5-tsf.dll'),
  (Join-Path $x86 'fcitx5-register.exe'), (Join-Path $x86 'fcitx5-tsf.dll'),
  (Join-Path $arm64 'fcitx5-tsf.dll'), (Join-Path $arm64 'fcitx5-tsf-forwarder.dll'))
foreach ($path in $required) {
  if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "Missing package input: $path" }
}
if (-not (Test-Path -LiteralPath $approvedIcon -PathType Leaf)) {
  throw "Missing approved application icon: $approvedIcon"
}
$bootstrapInfo = Get-Item -LiteralPath $bootstrap
$iconInfo = Get-Item -LiteralPath $approvedIcon
if ($bootstrapInfo.LastWriteTimeUtc -lt $iconInfo.LastWriteTimeUtc) {
  throw "Stale fcitx5-bootstrap.exe: rebuild after resources/icons/fcitx5.ico changed."
}

if (-not ('Fcitx5.StagePeResources' -as [type])) {
  Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

namespace Fcitx5
{
public static class StagePeResources
{
    private const uint LoadLibraryAsDatafile = 0x00000002;
    private const uint LoadLibraryAsImageResource = 0x00000020;
    private const int RtGroupIcon = 14;

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern IntPtr LoadLibraryEx(string fileName, IntPtr file, uint flags);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern IntPtr FindResource(IntPtr module, IntPtr name, IntPtr type);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool FreeLibrary(IntPtr module);

    public static bool HasGroupIcon(string fileName, int resourceId)
    {
        var module = LoadLibraryEx(fileName, IntPtr.Zero,
            LoadLibraryAsDatafile | LoadLibraryAsImageResource);
        if (module == IntPtr.Zero)
            return false;
        try
        {
            return FindResource(module, new IntPtr(resourceId),
                new IntPtr(RtGroupIcon)) != IntPtr.Zero;
        }
        finally
        {
            FreeLibrary(module);
        }
    }
}
}
'@ -Language CSharp -ErrorAction Stop
}

function Assert-ApprovedGroupIcon([string] $path, [string] $label) {
  if (-not [Fcitx5.StagePeResources]::HasGroupIcon($path, 101)) {
    throw "$label is missing RT_GROUP_ICON resource 101 from resources/icons/fcitx5.ico: $path"
  }
}

Assert-ApprovedGroupIcon $bootstrap 'fcitx5-bootstrap.exe'

New-Item -ItemType Directory -Force -Path $root, $artifacts | Out-Null
Copy-Item -LiteralPath (Join-Path $core 'bin') -Destination $root -Recurse
Copy-Item -LiteralPath (Join-Path $core 'lib') -Destination $root -Recurse
Copy-Item -LiteralPath (Join-Path $core 'share') -Destination $root -Recurse
# Drop build-time leftovers of the native install: CMake/pkg-config metadata,
# import libraries, Linux desktop integration files, shell scripts and the
# libime, Sogou, spelling and Rime dictionary tools, none of which the Windows runtime loads.
foreach ($relative in @('lib/cmake', 'lib/pkgconfig', 'share/cmake', 'share/metainfo',
                         'share/applications', 'share/fcitx5/testing',
                         'bin/fcitx5-configtool', 'bin/fcitx5-diagnose',
                         'bin/scel2org5.exe', 'bin/fcitx5-comp-spell-dict.exe',
                         'bin/rime_deployer.exe', 'bin/rime_dict_manager.exe',
                         'bin/rime_patch.exe', 'lib/fcitx5/libexec')) {
  $path = Join-Path $root $relative
  if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -Recurse -Force }
}
Get-ChildItem -LiteralPath (Join-Path $root 'bin') -Filter 'libime_*' -File |
  Remove-Item -Force
Get-ChildItem -LiteralPath (Join-Path $root 'lib') -Filter '*.a' -File |
  Remove-Item -Force
Get-ChildItem -LiteralPath (Join-Path $root 'lib/fcitx5') -Filter 'libtest*.dll' -File `
  -ErrorAction SilentlyContinue | Remove-Item -Force

# Table input methods name their dictionary by the build machine's absolute
# path, which does not exist on the user's machine. Move each dictionary to
# share/fcitx5/table and point File= there; Fcitx resolves a relative path
# against its data directories, the installed plugins' included.
$inputMethodDir = Join-Path $root 'share/fcitx5/inputmethod'
foreach ($conf in @(Get-ChildItem -LiteralPath $inputMethodDir -Filter '*.conf' -File)) {
  $text = [IO.File]::ReadAllText($conf.FullName)
  $match = [regex]::Match($text, '(?m)^File=(.*/share/libime/([A-Za-z0-9_.-]+\.dict))\r?$')
  if (-not $match.Success) { continue }
  $name = $match.Groups[2].Value
  $dictionary = Join-Path $root "share/libime/$name"
  if (-not (Test-Path -LiteralPath $dictionary -PathType Leaf)) {
    throw "$($conf.Name) names a dictionary the build did not install: $name"
  }
  $tableDir = Join-Path $root 'share/fcitx5/table'
  New-Item -ItemType Directory -Force -Path $tableDir | Out-Null
  Move-Item -LiteralPath $dictionary -Destination (Join-Path $tableDir $name) -Force
  $text = $text.Remove($match.Groups[1].Index, $match.Groups[1].Length).Insert(
    $match.Groups[1].Index, "table/$name")
  [IO.File]::WriteAllText($conf.FullName, $text, [Text.UTF8Encoding]::new($false))
}

# Optional plugins built with the core (Unikey, the Chinese Addons tables)
# leave the core payload. tools/release-plugin-artifacts.ps1 packages them
# from plugin-payloads, next to the stage.
$pluginPayloads = Join-Path $work 'plugin-payloads'
$pluginInventory = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'release-plugin-inventory.json') -Raw |
  ConvertFrom-Json
foreach ($plugin in @($pluginInventory.packages | Where-Object { -not $_.bundled })) {
  foreach ($relative in @($plugin.payload)) {
    $source = Join-Path $root $relative
    if (-not (Test-Path -LiteralPath $source -PathType Leaf)) {
      throw "Plugin $($plugin.id) payload is missing from the build: $relative"
    }
    $destination = Join-Path $pluginPayloads $relative
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $destination) | Out-Null
    Move-Item -LiteralPath $source -Destination $destination
  }
}

$bin = Join-Path $root 'bin'
foreach ($name in @('fcitx5-config.exe', 'fcitx5-control.exe', 'fcitx5-launcher.exe',
                     'fcitx5-ui.exe', 'fcitx5-register.exe', 'fcitx5-package.exe',
                     'fcitx5-downloader.exe', 'fcitx5-deployer.exe',
                     'fcitx5-updater.exe')) {
  Copy-Item -LiteralPath (Join-Path $x64 $name) -Destination $bin -Force
}
foreach ($name in @('Start Fcitx5.exe', 'Fcitx5 Settings.exe',
                     'Unregister Fcitx5.exe')) {
  Copy-Item -LiteralPath $bootstrap `
    -Destination (Join-Path $root $name) -Force
}

$bootstrapHash = (Get-FileHash -LiteralPath $bootstrap -Algorithm SHA256).Hash
foreach ($name in @('Start Fcitx5.exe', 'Fcitx5 Settings.exe',
                     'Unregister Fcitx5.exe')) {
  $finalPath = Join-Path $root $name
  Assert-ApprovedGroupIcon $finalPath $name
  $finalHash = (Get-FileHash -LiteralPath $finalPath -Algorithm SHA256).Hash
  if ($finalHash -ne $bootstrapHash) {
    throw "$name does not preserve the approved bootstrap PE resource chain."
  }
}
Copy-Item -LiteralPath (Join-Path $x86 'fcitx5-register.exe') `
  -Destination (Join-Path $bin 'fcitx5-register-x86.exe') -Force
New-Item -ItemType Directory -Force -Path (Join-Path $root 'tsf/x64'),
  (Join-Path $root 'tsf/x86'), (Join-Path $root 'tsf/arm64'), (Join-Path $bin 'locales'),
  (Join-Path $root 'themes'), (Join-Path $root 'data'),
  (Join-Path $root 'security') | Out-Null
Copy-Item -LiteralPath (Join-Path $x64 'fcitx5-tsf.dll') -Destination (Join-Path $root 'tsf/x64')
Copy-Item -LiteralPath (Join-Path $x86 'fcitx5-tsf.dll') -Destination (Join-Path $root 'tsf/x86')
# ARM64 Windows registers one DLL for native and emulated x64 apps: a
# forwarder that hands each process the DLL of its own architecture.
Copy-Item -LiteralPath (Join-Path $arm64 'fcitx5-tsf-forwarder.dll') `
  -Destination (Join-Path $root 'tsf/arm64/fcitx5-tsf.dll')
Copy-Item -LiteralPath (Join-Path $arm64 'fcitx5-tsf.dll') `
  -Destination (Join-Path $root 'tsf/arm64/fcitx5-tsf-arm64.dll')
Copy-Item -LiteralPath (Join-Path $x64 'fcitx5-tsf.dll') `
  -Destination (Join-Path $root 'tsf/arm64/fcitx5-tsf-x64.dll')
[IO.File]::WriteAllText((Join-Path $root 'tsf/arm64/fcitx5-tsf.generation'),
  "$Generation`n", [Text.UTF8Encoding]::new($false))
[IO.File]::WriteAllText((Join-Path $root 'tsf/x64/fcitx5-tsf.generation'),
  "$Generation`n", [Text.UTF8Encoding]::new($false))
[IO.File]::WriteAllText((Join-Path $root 'tsf/x86/fcitx5-tsf.generation'),
  "$Generation`n", [Text.UTF8Encoding]::new($false))
# A program without version information looks anonymous to users and suspicious
# to antivirus software.
Get-ChildItem -LiteralPath $root -Recurse -File |
  Where-Object { $_.Extension -in '.exe', '.dll' -and $_.Name -match 'fcitx5' -and
    $_.FullName -notlike '*\tsf\arm64\fcitx5-tsf.dll' -and $_.Name -notlike 'lib*' } |
  ForEach-Object {
    if (-not $_.VersionInfo.FileDescription -or -not $_.VersionInfo.FileVersion) {
      throw "$($_.FullName) has no version information."
    }
  }
Copy-Item -Path (Join-Path $repoRoot 'locales/*') -Destination (Join-Path $bin 'locales')
Copy-Item -Path (Join-Path $repoRoot 'resources/themes/*') `
  -Destination (Join-Path $root 'themes') -Recurse
# Color emoji for what the system emoji font lacks (Windows 10 stops at
# Emoji 12); the candidate window loads it only when such an emoji shows up.
New-Item -ItemType Directory -Force -Path (Join-Path $root 'share/fonts') | Out-Null
Copy-Item -Path (Join-Path $repoRoot 'resources/fonts/*') -Destination (Join-Path $root 'share/fonts')
Copy-Item -LiteralPath (Join-Path $repoRoot 'security/trusted-keys.template.json') `
  -Destination (Join-Path $root 'security/trusted-keys.json')
[IO.Directory]::CreateDirectory((Join-Path $outRoot 'release-tools')) | Out-Null
Copy-Item -LiteralPath (Join-Path $x64 'fcitx5-release-pqc-signer.exe') `
  -Destination (Join-Path $outRoot 'release-tools/fcitx5-release-pqc-signer.exe') -Force
[IO.File]::WriteAllText((Join-Path $root 'portable.flag'), "portable`n",
  [Text.UTF8Encoding]::new($false))

$runtimeRoot = Join-Path $root (Join-Path 'runtime' $Generation)
New-Item -ItemType Directory -Force -Path $runtimeRoot | Out-Null
foreach ($name in @('bin', 'lib', 'share', 'themes', 'data')) {
  $source = Join-Path $root $name
  if (Test-Path -LiteralPath $source) {
    Copy-Item -LiteralPath $source -Destination $runtimeRoot -Recurse
  }
}
Copy-Item -LiteralPath (Join-Path $root 'portable.flag') -Destination $runtimeRoot -Force

# Rime compiles its dictionaries on the first start, which takes ten seconds or
# more and writes them into the user's profile. The package carries them
# compiled instead: the packaged engine deploys once into a scratch profile and
# the binary files go next to the shipped data, where Rime looks for prebuilt
# ones. Rime rebuilds a file in the profile only when the user changes its
# source.
$rimeShared = Join-Path $runtimeRoot 'share/rime-data'
if (Test-Path -LiteralPath (Join-Path $rimeShared 'default.yaml') -PathType Leaf) {
  $packagedEngine = Join-Path $runtimeRoot 'bin/fcitx5-engine.exe'
  $savedRimeEnvironment = @{}
  foreach ($name in 'FCITX_USER_DATA_ROOT', 'FCITX5_RELEASE_GENERATION') {
    $savedRimeEnvironment[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
  }
  $scratchRoots = @()
  function Start-RimeInScratchProfile([scriptblock] $Prepare) {
    $scratch = Join-Path ([IO.Path]::GetTempPath()) ('fcitx-rime-prebuild-' + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Force -Path (Join-Path $scratch 'Fcitx5/rime') | Out-Null
    [IO.File]::WriteAllText((Join-Path $scratch 'Fcitx5/config.toml'),
      "format_version = 1`n`n[input_methods]`nenabled = [`"rime`"]`ndefault = `"rime`"`n",
      [Text.UTF8Encoding]::new($false))
    if ($Prepare) { & $Prepare (Join-Path $scratch 'Fcitx5/rime') }
    [Environment]::SetEnvironmentVariable('FCITX_USER_DATA_ROOT', $scratch, 'Process')
    $watch = [Diagnostics.Stopwatch]::StartNew()
    & $packagedEngine --set-input-method rime | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'The packaged engine could not deploy Rime.' }
    $watch.Stop()
    [pscustomobject]@{ Root = $scratch; Milliseconds = $watch.ElapsedMilliseconds }
  }
  # Rime writes each source file's modification time into the compiled scheme, and a checksum
  # of that into the spelling files. The times of a fresh checkout differ from build to build,
  # so the same data gave different compiled files, and every update downloaded the whole data
  # pack again. A time taken from the file's content is the same for the same content and
  # still changes when the content does. Even seconds survive a ZIP archive.
  function Set-ContentTimes([string] $Directory) {
    $epoch = [datetime]::new(2024, 1, 1, 0, 0, 0, [DateTimeKind]::Utc)
    foreach ($file in Get-ChildItem -LiteralPath $Directory -Recurse -File) {
      $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash
      $seconds = [Convert]::ToInt32($hash.Substring(0, 6), 16) -band 0xFFFFFE
      $file.LastWriteTimeUtc = $epoch.AddSeconds($seconds)
    }
  }
  try {
    [Environment]::SetEnvironmentVariable('FCITX5_RELEASE_GENERATION', $Generation, 'Process')
    foreach ($sharedRoot in (Join-Path $root 'share/rime-data'), $rimeShared) {
      Set-ContentTimes $sharedRoot
    }
    # An engine that ends by a failure says why on its error stream; the launcher records it.
    $ErrorActionPreferenceSaved = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    $rejected = (& $packagedEngine --test-invalid-parameter 2>&1 | Out-String)
    $rejectedExit = $LASTEXITCODE
    $lastWords = (& $packagedEngine --test-fatal-report 2>&1 | Out-String)
    $fatalExit = $LASTEXITCODE
    $ErrorActionPreference = $ErrorActionPreferenceSaved
    Write-Host "invalid-parameter exit=$rejectedExit"
    Write-Host $rejected
    if ($rejectedExit -ne 0 -or $rejected -notmatch 'engine failure avoided' -or
        $rejected -notmatch 'invalid parameter survived') {
      throw 'A rejected C runtime argument ended the engine.'
    }
    Write-Host "fatal-report exit=$('0x{0:x8}' -f $fatalExit)"
    Write-Host $lastWords
    if ($lastWords -notmatch 'engine failure' -or $lastWords -notmatch 'fatal report test' -or
        $lastWords -notmatch 'at fcitx5-engine\.exe\+0x') {
      throw 'The engine did not say why it ended.'
    }
    $compile = Start-RimeInScratchProfile
    $scratchRoots += $compile.Root
    $compiled = @(Get-ChildItem -LiteralPath (Join-Path $compile.Root 'Fcitx5/rime/build') -File -Filter '*.bin')
    if (-not ($compiled | Where-Object Name -eq 'rime_frost.table.bin')) {
      throw 'Rime did not compile rime_frost.table.bin from the packaged data.'
    }
    foreach ($sharedRoot in (Join-Path $root 'share/rime-data'), $rimeShared) {
      $prebuilt = Join-Path $sharedRoot 'build'
      New-Item -ItemType Directory -Force -Path $prebuilt | Out-Null
      $compiled | Copy-Item -Destination $prebuilt -Force
      # The word lists behind rime_frost.table.bin are 65 MB of text that Rime
      # would only read again to compare checksums. Without them it uses the
      # compiled table, also for the double pinyin schemes. Who builds a word
      # list on top of them imports the full scheme on the Rime page.
      foreach ($source in 'cn_dicts', 'cn_dicts_cell', 'rime_frost.dict.yaml') {
        Remove-Item -LiteralPath (Join-Path $sharedRoot $source) -Recurse -Force
      }
    }
    # A double pinyin scheme compiles its own spellings from the table, and a
    # table left in the profile by an older version gives way to the packaged one.
    $fresh = Start-RimeInScratchProfile {
      param($Profile)
      New-Item -ItemType Directory -Path (Join-Path $Profile 'build') | Out-Null
      [IO.File]::WriteAllText((Join-Path $Profile 'build/rime_frost.table.bin'), 'outdated')
      [IO.File]::WriteAllText((Join-Path $Profile 'default.custom.yaml'),
        "patch:`n  schema_list:`n    - schema: rime_frost`n    - schema: rime_frost_double_pinyin_flypy`n")
    }
    $scratchRoots += $fresh.Root
    $recompiled = @(Get-ChildItem -LiteralPath (Join-Path $fresh.Root 'Fcitx5/rime/build') -File `
      -Filter '*.table.bin' -ErrorAction SilentlyContinue)
    if ($recompiled.Count -gt 0) {
      throw "Rime compiled $($recompiled.Name -join ', ') again although the package carries them prebuilt."
    }
    if (-not (Test-Path -LiteralPath (
          Join-Path $fresh.Root 'Fcitx5/rime/build/rime_frost_double_pinyin_flypy.prism.bin'))) {
      throw 'Rime could not prepare a double pinyin scheme from the packaged table.'
    }
    # Fast typing in the packaged scheme: what a key costs and whether memory
    # grows. The profile that started from the packaged tables has the default
    # scheme first.
    $typingClient = Join-Path $repoRoot 'out/build/windows-x64-dev/Release/engine_e2e.exe'
    if (-not (Test-Path -LiteralPath $typingClient -PathType Leaf)) {
      throw "The typing cost check needs $typingClient."
    }
    $savedNamespace = [Environment]::GetEnvironmentVariable('FCITX5_TEST_NAMESPACE', 'Process')
    try {
      [Environment]::SetEnvironmentVariable('FCITX_USER_DATA_ROOT', $fresh.Root, 'Process')
      [Environment]::SetEnvironmentVariable('FCITX5_TEST_NAMESPACE',
        'typing-cost-' + [guid]::NewGuid().ToString('N'), 'Process')
      & $typingClient $packagedEngine --rime-typing-cost
      if ($LASTEXITCODE -ne 0) { throw 'Typing in the packaged Rime scheme is over budget.' }
      # The same typing without the scheme's Lua scripts, to show their share.
      $plain = Start-RimeInScratchProfile {
        param($Profile)
        [IO.File]::WriteAllText((Join-Path $Profile 'rime_frost.custom.yaml'), @'
patch:
  engine/processors:
    - ascii_composer
    - recognizer
    - key_binder
    - speller
    - punctuator
    - selector
    - navigator
    - express_editor
  engine/translators:
    - punct_translator
    - script_translator
    - table_translator@custom_phrase
    - table_translator@melt_eng
    - table_translator@cn_en
  engine/filters:
    - simplifier@emoji
    - simplifier@traditionalize
    - uniquifier
'@)
      }
      $scratchRoots += $plain.Root
      [Environment]::SetEnvironmentVariable('FCITX_USER_DATA_ROOT', $plain.Root, 'Process')
      & $typingClient $packagedEngine --rime-typing-cost-plain
      if ($LASTEXITCODE -ne 0) { throw 'Typing in the packaged Rime scheme without scripts failed.' }
      # Typing comes first: the engine must stay up through keys of every kind, every menu
      # entry, deploying and a restart, in the packaged scheme and in one this project does
      # not ship, which brings Lua scripts that no other test here has seen.
      [Environment]::SetEnvironmentVariable('FCITX_USER_DATA_ROOT', $fresh.Root, 'Process')
      & $typingClient $packagedEngine --scheme-walk
      if ($LASTEXITCODE -ne 0) { throw 'The engine did not survive the packaged Rime scheme.' }
      $foreignScheme = $null
      try {
        $headers = @{ 'User-Agent' = 'fcitx5-windows-next-ci' }
        if ($env:GH_TOKEN) { $headers.Authorization = "Bearer $env:GH_TOKEN" }
        $release = Invoke-RestMethod -Headers $headers -TimeoutSec 60 `
          'https://api.github.com/repos/0x696c757a696f/eosphoros-keytao/releases/latest'
        $asset = $release.assets | Where-Object name -like 'eosphoros-rime-full.*' | Select-Object -First 1
        $archive = Join-Path ([IO.Path]::GetTempPath()) ('fcitx-foreign-scheme-' + [guid]::NewGuid().ToString('N'))
        Invoke-WebRequest $asset.browser_download_url -OutFile "$archive.zip" -TimeoutSec 300
        Expand-Archive "$archive.zip" $archive
        Remove-Item -LiteralPath "$archive.zip" -Force
        $scratchRoots += $archive
        $foreignScheme = Split-Path -Parent (
          Get-ChildItem $archive -Recurse -Filter 'eosphoros.schema.yaml' | Select-Object -First 1).FullName
      } catch {
        # A download that fails is the network's doing and must not stop a build. It is said
        # loudly, because without it the scheme check below did not run.
        Write-Warning "The scheme this project does not ship could not be downloaded: $_"
        Write-Host '::warning title=Foreign scheme check skipped::The scheme download failed.'
      }
      if ($foreignScheme) {
        $foreign = Start-RimeInScratchProfile {
          param($Profile)
          Copy-Item (Join-Path $foreignScheme '*') $Profile -Recurse -Force
          [IO.File]::WriteAllText((Join-Path $Profile 'default.custom.yaml'),
            "patch:`n  schema_list:`n    - schema: eosphoros`n")
        }
        $scratchRoots += $foreign.Root
        [Environment]::SetEnvironmentVariable('FCITX_USER_DATA_ROOT', $foreign.Root, 'Process')
        & $typingClient $packagedEngine --scheme-walk
        if ($LASTEXITCODE -ne 0) { throw 'The engine did not survive a scheme this project does not ship.' }
      }
    } finally {
      [Environment]::SetEnvironmentVariable('FCITX5_TEST_NAMESPACE', $savedNamespace, 'Process')
    }
    Write-Host ('rime-prebuilt-files={0} rime-prebuilt-kib={1} rime-compile-start-ms={2} rime-packaged-first-start-ms={3}' -f
      $compiled.Count, [int](($compiled | Measure-Object Length -Sum).Sum / 1024),
      $compile.Milliseconds, $fresh.Milliseconds)
    $compiled | Sort-Object Name | ForEach-Object {
      Write-Host ('  {0} {1}' -f (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.Substring(0, 16), $_.Name)
    }
  } finally {
    foreach ($name in $savedRimeEnvironment.Keys) {
      [Environment]::SetEnvironmentVariable($name, $savedRimeEnvironment[$name], 'Process')
    }
    foreach ($scratch in $scratchRoots) {
      Remove-Item -LiteralPath $scratch -Recurse -Force -ErrorAction SilentlyContinue
    }
  }
}
& (Join-Path $PSScriptRoot 'write-data-pack-list.ps1') -Root $root
$currentGeneration = [ordered]@{
  format_version = 1
  current_generation = $Generation
  previous_generation = ''
  build_id = $sourceCommit
}
[IO.File]::WriteAllText((Join-Path $root 'current.json'),
  (($currentGeneration | ConvertTo-Json -Depth 3) + "`n"), [Text.UTF8Encoding]::new($false))

# The runtime generation is a derived copy of the top-level payload: the
# installer stores it once and portable copies create it on first start, so
# the manifest lists only the top-level files.
$runtimeParent = Join-Path $root 'runtime'
$runtimePrefix = $runtimeParent + [IO.Path]::DirectorySeparatorChar
$files = Get-ChildItem -LiteralPath $root -File -Recurse |
  Where-Object { -not $_.FullName.StartsWith($runtimePrefix, [StringComparison]::OrdinalIgnoreCase) } |
  Sort-Object FullName | ForEach-Object {
  [ordered]@{
    path = [IO.Path]::GetRelativePath($root, $_.FullName).Replace('\', '/')
    size = $_.Length
    sha256 = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
  }
}
$manifest = [ordered]@{
  format_version = 1
  product = 'fcitx5-windows-next'
  version = $Version
  channel = $Channel
  release_generation = $Generation
  source_commit = $sourceCommit
  source_tree_clean = @((git -C $repoRoot status --porcelain=v1 --untracked-files=all)).Count -eq 0
  architecture = 'x64-with-x86-arm64-tsf'
  files = @($files)
}
[IO.File]::WriteAllText((Join-Path $root 'manifest.json'),
  (($manifest | ConvertTo-Json -Depth 5) + "`n"), [Text.UTF8Encoding]::new($false))

function Write-PayloadSizeReport([string] $payloadRoot) {
  $all = @(Get-ChildItem -LiteralPath $payloadRoot -File -Recurse)
  $total = ($all | Measure-Object -Property Length -Sum).Sum
  Write-Host ('Payload: {0} files, {1:N1} MiB' -f $all.Count, ($total / 1MB))
  $all | Group-Object {
    $parts = [IO.Path]::GetRelativePath($payloadRoot, $_.FullName).Replace('\', '/').Split('/')
    if ($parts.Count -gt 2) { $parts[0] + '/' + $parts[1] } else { $parts[0] }
  } | ForEach-Object {
    [pscustomobject]@{
      Directory = $_.Name
      Files = $_.Count
      MiB = [math]::Round((($_.Group | Measure-Object -Property Length -Sum).Sum / 1MB), 2)
    }
  } | Sort-Object MiB -Descending | Format-Table -AutoSize | Out-String -Width 200 | Write-Host
  $all | Sort-Object Length -Descending | Select-Object -First 40 | ForEach-Object {
    [pscustomobject]@{
      Path = [IO.Path]::GetRelativePath($payloadRoot, $_.FullName).Replace('\', '/')
      MiB = [math]::Round($_.Length / 1MB, 2)
    }
  } | Format-Table -AutoSize | Out-String -Width 200 | Write-Host
}
Write-PayloadSizeReport $root

$artifactSuffix = if ($Channel -eq 'stable') { '' } else { "-$Channel" }
$portable = Join-Path $artifacts "fcitx5-windows-$Version$artifactSuffix-portable.zip"
# Portable archives leave the runtime generation out; "Start Fcitx5.exe"
# creates it from the top-level payload on first start.
$heldRuntime = Join-Path $work 'runtime-held'
Move-Item -LiteralPath $runtimeParent -Destination $heldRuntime
try {
  Compress-Archive -Path $root -DestinationPath $portable -CompressionLevel Optimal -Force
} finally {
  Move-Item -LiteralPath $heldRuntime -Destination $runtimeParent
}
if (-not $SkipInstaller) {
  & (Join-Path $PSScriptRoot 'prepare-package-toolchains.ps1')
  $iscc = Join-Path $repoRoot 'out/toolchains/inno-7.0.2/ISCC.exe'
  # Build to the immutable per-stage directory first. Antivirus and Explorer may briefly hold the
  # previously published fixed-name installer; compiling directly over it makes that transient
  # Windows lock look like a source/build failure.
  $installerOutput = Join-Path $work 'installer-output'
  New-Item -ItemType Directory -Force -Path $installerOutput | Out-Null
  & $iscc "/DProductVersion=$Version" "/DReleaseChannel=$Channel" `
    "/DReleaseGeneration=$Generation" `
    "/DStageDir=$root" "/DArtifactDir=$installerOutput" `
    (Join-Path $repoRoot 'installer/fcitx5-windows.iss')
  if ($LASTEXITCODE -ne 0) { throw 'Inno Setup package build failed.' }
  $installerName = "fcitx5-windows-$Version$artifactSuffix-setup.exe"
  $stagedInstaller = Join-Path $installerOutput $installerName
  $publishedInstaller = Join-Path $artifacts $installerName
  $published = $false
  for ($attempt = 1; $attempt -le 20 -and -not $published; $attempt++) {
    try {
      Copy-Item -LiteralPath $stagedInstaller -Destination $publishedInstaller -Force
      $published = $true
    } catch [IO.IOException] {
      if ($attempt -eq 20) { throw }
      Start-Sleep -Milliseconds 250
    }
  }
  # The online installer and its data pack need 7-Zip, which CI runners have;
  # local package builds without it keep the full installer only.
  if ((Get-Command 7z.exe -ErrorAction SilentlyContinue) -or
      (Test-Path -LiteralPath (Join-Path $env:ProgramFiles '7-Zip\7z.exe'))) {
    & (Join-Path $PSScriptRoot 'build-online-installer.ps1') -StageRoot $root `
      -OutputDirectory $artifacts -Version $Version -Channel $Channel -Generation $Generation |
      Out-Null
  } else {
    Write-Warning '7-Zip was not found; the online installer and data pack were not built.'
  }
}
[IO.File]::WriteAllText((Join-Path $outRoot 'current-stage.txt'), $root,
  [Text.UTF8Encoding]::new($false))
Get-ChildItem -LiteralPath $artifacts -File | ForEach-Object {
  Write-Host ('{0}: {1:N1} MiB' -f $_.Name, ($_.Length / 1MB))
}
Write-Host "Package artifacts staged from one build: $artifacts"
