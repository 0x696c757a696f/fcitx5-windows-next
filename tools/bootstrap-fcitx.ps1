[CmdletBinding()]
param(
  [switch] $VerifyOnly,
  [switch] $VerifyPatchesOnly,
  [switch] $SkipToolchainSync,
  [string] $SourcesRoot,
  [string] $BuildRoot,
  [string] $StageRoot,
  # The engine names its pipes after the release channel; it must match the
  # launcher, TSF and Control of the package it ships in.
  [ValidatePattern('^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$')]
  [string] $Version = '0.1.0',
  [ValidateSet('stable', 'beta', 'nightly')]
  [string] $Channel = 'stable'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$repoRoot = [IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot))
$outRoot = Join-Path $repoRoot 'out'
$downloads = Join-Path $outRoot 'downloads'
$toolchain = Join-Path $outRoot 'toolchains/msys64'
$sources = if ($SourcesRoot) { [IO.Path]::GetFullPath($SourcesRoot) } else {
  Join-Path $outRoot 'sources'
}
$buildRoot = if ($BuildRoot) { [IO.Path]::GetFullPath($BuildRoot) } else {
  Join-Path $outRoot 'build'
}
$stage = if ($StageRoot) { [IO.Path]::GetFullPath($StageRoot) } else {
  Join-Path $outRoot 'stage/fcitx5'
}
$archiveName = 'msys2-base-x86_64-20260611.tar.xz'
$archiveHash = 'A2D047E8EE213C3C6A49A8DE427EB1069DF12207C0422FF1B3CBB5C905C34221'
$signingFingerprint = '0EBF782C5D53F7E5FB02A66746BD761F7A49B0EC'

foreach ($root in @($sources, $buildRoot, $stage)) {
  $outPrefix = $outRoot.TrimEnd('\') + '\'
  if (-not $root.StartsWith($outPrefix, [StringComparison]::OrdinalIgnoreCase)) {
    throw "Bootstrap root must remain under $outRoot`: $root"
  }
}

$sourcePins = @(
  @{ Name = 'fcitx5'; Url = 'https://github.com/fcitx/fcitx5.git'; Commit = '2dbe1c7b83e3ad7b89820eb827e6b5c1ae9e8545' },
  @{ Name = 'libime'; Url = 'https://github.com/fcitx/libime.git'; Commit = 'af6cc5ae81c956ec828c51f8dd9890372d8f959a' },
  @{ Name = 'fcitx5-chinese-addons'; Url = 'https://github.com/fcitx/fcitx5-chinese-addons.git'; Commit = '4492942680f567d22e26cb46b76923fe7321367a' },
  @{ Name = 'fcitx5-rime'; Url = 'https://github.com/fcitx/fcitx5-rime.git'; Commit = '6ba1fa41f281b89f8b2e5596816af5bba6171c3c' },
  @{ Name = 'fcitx5-lua'; Url = 'https://github.com/fcitx/fcitx5-lua.git'; Commit = '89159cdebf748a891c9fbda1f56adc0df5793f28' },
  @{ Name = 'fcitx5-unikey'; Url = 'https://github.com/fcitx/fcitx5-unikey.git'; Commit = '722076b755bfcc49d677c3316d7fdf26623d85b6' },
  @{ Name = 'librime'; Url = 'https://github.com/rime/librime.git'; Commit = '4e056fe1ee3bf55b92c53835f661919c499e98c2' },
  @{ Name = 'librime-lua'; Url = 'https://github.com/hchunhui/librime-lua.git'; Commit = 'bebfd62163b108f697b8da9fff39194c5c8892a6' },
  @{ Name = 'librime-octagram'; Url = 'https://github.com/lotem/librime-octagram.git'; Commit = '57d18b9f58e5284bd891d559f6bdd16cf60341e9' },
  @{ Name = 'librime-proto'; Url = 'https://github.com/lotem/librime-proto.git'; Commit = '657a923cd4c333e681dc943e6894e6f6d42d25b4' },
  @{ Name = 'librime-predict'; Url = 'https://github.com/rime/librime-predict.git'; Commit = '920bd41ebf6f9bf6855d14fbe80212e54e749791' },
  @{ Name = 'librime-js-plugin'; Url = 'https://github.com/WhiredPlanck/librime-js-plugin.git'; Commit = 'b62c8252af5bd59c3345ca1f62436cc26cbad468' },
  # The Rime data shipped with the program: 白霜拼音, whose default.yaml makes
  # it Rime's default scheme. Other schemes are downloaded from Settings.
  @{ Name = 'rime-frost'; Url = 'https://github.com/gaboolic/rime-frost.git'; Commit = '8458c692b85ceb466de7d87a6cda93c25ff28182' }
)

$patchPins = @(
  @{ Source = 'fcitx5'; File = 'fcitx5-windows-core-portability.patch' },
  @{ Source = 'fcitx5'; File = 'fcitx5-windows-user-data-root.patch' },
  @{ Source = 'fcitx5'; File = 'fcitx5-windows-share-input-state.patch' },
  @{ Source = 'fcitx5'; File = 'fcitx5-windows-i18n.patch' },
  @{ Source = 'fcitx5'; File = 'fcitx5-windows-unload-addon.patch' },
  @{ Source = 'libime'; File = 'libime-windows-model-dirs.patch' },
  @{ Source = 'fcitx5-chinese-addons'; File = 'fcitx5-chinese-addons-msys2-clang-libcxx.patch' },
  @{ Source = 'fcitx5-chinese-addons'; File = 'fcitx5-chinese-addons-windows-defaults.patch' },
  @{ Source = 'fcitx5-rime'; File = 'fcitx5-rime-windows-paths.patch' },
  @{ Source = 'fcitx5-rime'; File = 'fcitx5-rime-windows-switch-commit-raw.patch' },
  @{ Source = 'fcitx5-rime'; File = 'fcitx5-rime-windows-default-schema.patch' },
  @{ Source = 'fcitx5-rime'; File = 'fcitx5-rime-windows-remember-switches.patch' },
  @{ Source = 'fcitx5-lua'; File = 'fcitx5-lua-windows-lua54.patch' },
  @{ Source = 'librime'; File = 'librime-msys2-clang-windows.patch' }
  @{ Source = 'librime-lua'; File = 'librime-lua-script-gc.patch' }
  @{ Source = 'fcitx5-unikey'; File = 'fcitx5-unikey-disable-test-frontend.patch' }
  @{ Source = 'fcitx5-unikey'; File = 'fcitx5-unikey-static-linkage.patch' }
)

$packagePins = @(
  'mingw-w64-clang-x86_64-clang=22.1.8-2',
  'mingw-w64-clang-x86_64-clang-libs=22.1.8-2',
  'mingw-w64-clang-x86_64-compiler-rt=22.1.8-2',
  'mingw-w64-clang-x86_64-llvm-libs=22.1.8-2',
  'mingw-w64-clang-x86_64-llvm-tools=22.1.8-2',
  'mingw-w64-clang-x86_64-lld=22.1.8-2',
  'mingw-w64-clang-x86_64-cmake=4.4.2-2',
  'mingw-w64-clang-x86_64-ninja=1.13.2-1',
  'mingw-w64-clang-x86_64-extra-cmake-modules=6.29.0-1',
  'mingw-w64-clang-x86_64-boost=1.91.0-3',
  'mingw-w64-clang-x86_64-boost-libs=1.91.0-3',
  'mingw-w64-clang-x86_64-icu=78.3-4',
  'mingw-w64-clang-x86_64-libuv=1.52.1-1',
  'mingw-w64-clang-x86_64-dlfcn=1.4.2-1',
  'mingw-w64-clang-x86_64-gettext-tools=1.0-1',
  'mingw-w64-clang-x86_64-gettext-runtime=1.0-1',
  'mingw-w64-clang-x86_64-zstd=1.5.7-2',
  'mingw-w64-clang-x86_64-libiconv=1.19-1',
  'mingw-w64-clang-x86_64-libc++=22.1.8-1',
  'mingw-w64-clang-x86_64-libunwind=22.1.8-1',
  'mingw-w64-clang-x86_64-libwinpthread=14.0.0.r302.gd7f3c5201-1',
  'mingw-w64-clang-x86_64-winpthreads=14.0.0.r302.gd7f3c5201-1',
  'mingw-w64-clang-x86_64-pkgconf=1~3.0.5-1',
  'mingw-w64-clang-x86_64-capnproto=1.4.0-3',
  'mingw-w64-clang-x86_64-gflags=2.3.0-1',
  'mingw-w64-clang-x86_64-glog=0.7.1-10',
  'mingw-w64-clang-x86_64-leveldb=1.23-3',
  'mingw-w64-clang-x86_64-librime=1.17.0-1',
  'mingw-w64-clang-x86_64-librime-data=0.0.0.20251229-1',
  'mingw-w64-clang-x86_64-lua54=5.4.8-1',
  'mingw-w64-clang-x86_64-marisa=0.2.7-1',
  'mingw-w64-clang-x86_64-opencc=1.3.1-1',
  'mingw-w64-clang-x86_64-rime-bopomofo=0.0.0.20260106-1',
  'mingw-w64-clang-x86_64-rime-cangjie=0.0.0.20240325-1',
  'mingw-w64-clang-x86_64-rime-essay=0.0.0.20260106-1',
  'mingw-w64-clang-x86_64-rime-luna-pinyin=0.0.0.20260106-1',
  'mingw-w64-clang-x86_64-rime-prelude=0.0.0.20251229-1',
  'mingw-w64-clang-x86_64-rime-stroke=0.0.0.20250923-1',
  'mingw-w64-clang-x86_64-rime-terra-pinyin=0.0.0.20251206-1',
  'mingw-w64-clang-x86_64-yaml-cpp=0.9.0-1',
  'gettext-runtime=0.22.5-2',
  'gettext-tools=0.22.5-2'
)

function Invoke-Checked([string] $Executable, [string[]] $Arguments) {
  & $Executable @Arguments
  if ($LASTEXITCODE -ne 0) {
    throw "Command failed ($LASTEXITCODE): $Executable $($Arguments -join ' ')"
  }
}

function Convert-ToMsysPath([string] $Path) {
  $full = [IO.Path]::GetFullPath($Path).Replace('\', '/')
  if ($full -notmatch '^(?<drive>[A-Za-z]):(?<tail>/.*)$') {
    throw "Cannot convert path for MSYS2: $full"
  }
  return "/$($Matches.drive.ToLowerInvariant())$($Matches.tail)"
}

function Invoke-Msys([string] $Command) {
  $bash = Join-Path $toolchain 'usr/bin/bash.exe'
  $previousMsystem = [Environment]::GetEnvironmentVariable('MSYSTEM', 'Process')
  $previousChere = [Environment]::GetEnvironmentVariable('CHERE_INVOKING', 'Process')
  try {
    # Enter the real CLANG64 subsystem so CMake never mixes MSYS /usr headers
    # into native Windows binaries.
    [Environment]::SetEnvironmentVariable('MSYSTEM', 'CLANG64', 'Process')
    [Environment]::SetEnvironmentVariable('CHERE_INVOKING', '1', 'Process')
    Invoke-Checked $bash @('-lc', "set -e; $Command")
  } finally {
    [Environment]::SetEnvironmentVariable('MSYSTEM', $previousMsystem, 'Process')
    [Environment]::SetEnvironmentVariable('CHERE_INVOKING', $previousChere, 'Process')
  }
}

# MSYS2 mirrors rate-limit bursts (HTTP 429); pacman keeps what it already
# downloaded, so a retry after a short wait usually completes.
function Invoke-MsysDownload([string] $Command) {
  for ($attempt = 1; ; $attempt++) {
    try {
      Invoke-Msys $Command
      return
    } catch {
      if ($attempt -ge 4) { throw }
      $delay = 15 * [Math]::Pow(2, $attempt - 1)
      Write-Warning "Attempt $attempt failed; retrying in $delay s: $_"
      Start-Sleep -Seconds $delay
    }
  }
}

function Get-RepositoryGitPrefix([string] $Repository) {
  $safeDirectory = [IO.Path]::GetFullPath($Repository).Replace('\', '/')
  return @('-c', "safe.directory=$safeDirectory", '-C', $Repository)
}

function Apply-PinnedPatch([string] $Repository, [string] $Patch) {
  $gitPrefix = Get-RepositoryGitPrefix $Repository
  & git @gitPrefix apply --check $Patch 2>$null
  if ($LASTEXITCODE -eq 0) {
    Invoke-Checked git ($gitPrefix + @('apply', $Patch))
    return
  }

  & git @gitPrefix apply --reverse --check $Patch 2>$null
  if ($LASTEXITCODE -eq 0) {
    Write-Host "Pinned patch already applied: $([IO.Path]::GetFileName($Patch))"
    return
  }

  throw "Pinned patch does not apply cleanly: $Patch"
}

function Assert-PatchCompatibility {
  foreach ($pin in $patchPins) {
    $repository = Join-Path $sources $pin.Source
    $patch = Join-Path $repoRoot "third_party/patches/$($pin.File)"
    if (-not (Test-Path -LiteralPath $patch -PathType Leaf)) {
      throw "Missing pinned patch: $patch"
    }
    $gitPrefix = Get-RepositoryGitPrefix $repository
    $forward = (& git @gitPrefix apply --check $patch 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -eq 0) {
      Write-Host "Patch compatibility: APPLY-CLEAN $($pin.File)"
      continue
    }
    $reverse = (& git @gitPrefix apply --reverse --check $patch 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -eq 0) {
      Write-Host "Patch compatibility: ALREADY-APPLIED $($pin.File)"
      continue
    }
    throw "Patch compatibility failed for $($pin.Source)/$($pin.File): $forward`n$reverse"
  }
}

function Ensure-PluginJunction([string] $Link, [string] $Target) {
  if (Test-Path -LiteralPath $Link) {
    $item = Get-Item -LiteralPath $Link -Force
    $targetItem = Get-Item -LiteralPath $Target -Force
    $expectedTarget = if ($targetItem.LinkType -eq 'Junction') {
      $targetItem.Target
    } else {
      $Target
    }
    if ($item.LinkType -eq 'Junction' -and
        [IO.Path]::GetFullPath($item.Target) -eq [IO.Path]::GetFullPath($expectedTarget)) {
      return
    }
    throw "Unexpected file at pinned Rime plugin path: $Link"
  }
  New-Item -ItemType Junction -Path $Link -Target $Target | Out-Null
}

function Assert-SourcePins {
  foreach ($pin in $sourcePins) {
    $path = Join-Path $sources $pin.Name
    if (-not (Test-Path -LiteralPath (Join-Path $path '.git'))) {
      throw "Missing pinned source checkout: $($pin.Name)"
    }
    $gitPrefix = Get-RepositoryGitPrefix $path
    $actual = (& git @gitPrefix rev-parse HEAD).Trim()
    if ($LASTEXITCODE -ne 0 -or $actual -ne $pin.Commit) {
      throw "Unexpected $($pin.Name) commit: $actual"
    }
  }
}

function Assert-Pins {
  $archive = Join-Path $downloads $archiveName
  if (-not (Test-Path -LiteralPath $archive -PathType Leaf) -or
      (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $archiveHash) {
    throw 'Pinned MSYS2 archive is missing or has the wrong SHA-256.'
  }
  Assert-SourcePins
  Assert-PatchCompatibility
  $actualPackages = Invoke-Msys 'pacman -Q'
  foreach ($pin in $packagePins) {
    $parts = $pin.Split('=', 2)
    if ($actualPackages -notcontains "$($parts[0]) $($parts[1])") {
      throw "Missing exact package pin: $pin"
    }
  }
  Write-Host 'Fcitx toolchain, package and source pins verified.'
}

if ($VerifyOnly) {
  Assert-Pins
  return
}

if ($VerifyPatchesOnly) {
  Assert-SourcePins
  Assert-PatchCompatibility
  return
}

New-Item -ItemType Directory -Force -Path $downloads, $sources | Out-Null
$archive = Join-Path $downloads $archiveName
$signature = "$archive.sig"
$baseUrl = "https://repo.msys2.org/distrib/x86_64/$archiveName"
if (-not (Test-Path -LiteralPath $archive)) {
  Invoke-WebRequest -Uri $baseUrl -OutFile $archive
}
if (-not (Test-Path -LiteralPath $signature)) {
  Invoke-WebRequest -Uri "$baseUrl.sig" -OutFile $signature
}
if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $archiveHash) {
  throw 'MSYS2 archive SHA-256 mismatch.'
}

$gpg = Join-Path $toolchain 'usr/bin/gpg.exe'
if (-not (Test-Path -LiteralPath $gpg -PathType Leaf)) {
  $gpg = (Get-Command gpg.exe -ErrorAction Stop).Source
}
$gpgHome = Join-Path $outRoot 'gnupg'
New-Item -ItemType Directory -Force -Path $gpgHome | Out-Null
$gpgHomeMsys = Convert-ToMsysPath $gpgHome
Invoke-Checked $gpg @('--homedir', $gpgHomeMsys, '--batch', '--keyserver',
  'hkps://keyserver.ubuntu.com', '--recv-keys', $signingFingerprint)
$status = (& $gpg --homedir $gpgHomeMsys --batch --status-fd 1 --verify $signature $archive 2>$null | Out-String)
if ($LASTEXITCODE -ne 0 -or $status -notmatch "VALIDSIG .* $signingFingerprint(?:\r?\n|$)") {
  throw 'MSYS2 signature or primary signing fingerprint verification failed.'
}

if (-not (Test-Path -LiteralPath (Join-Path $toolchain 'usr/bin/bash.exe'))) {
  $xz = (Get-Command xz.exe -ErrorAction Stop).Source
  $tarFile = Join-Path $downloads 'msys2-base-x86_64-20260611.tar'
  Invoke-Checked $xz @('-d', '-k', '-f', $archive)
  Invoke-Checked tar.exe @('-xf', $tarFile, '-C', (Join-Path $outRoot 'toolchains'))
}

# MSYS2's first-start hook otherwise copies the Windows hosts file into the
# portable tree. Create bounded local files before any MSYS process starts.
$etc = Join-Path $toolchain 'etc'
[IO.File]::WriteAllText((Join-Path $etc 'hosts'), "127.0.0.1 localhost`n::1 localhost`n",
  [Text.UTF8Encoding]::new($false))
foreach ($name in @('protocols', 'services', 'networks')) {
  $path = Join-Path $etc $name
  if (-not (Test-Path -LiteralPath $path)) {
    [IO.File]::WriteAllText($path, "", [Text.UTF8Encoding]::new($false))
  }
}

if (-not $SkipToolchainSync) {
  Invoke-MsysDownload "pacman -Syu --noconfirm"
  # Install the exact pinned builds rather than whatever the sync database
  # currently offers, so a fresh toolchain matches Assert-Pins.
  $packageUrls = $packagePins | ForEach-Object {
    $parts = $_.Split('=', 2)
    if ($parts[0].StartsWith('mingw-w64-clang-x86_64-', [StringComparison]::Ordinal)) {
      "https://repo.msys2.org/mingw/clang64/$($parts[0])-$($parts[1])-any.pkg.tar.zst"
    } else {
      "https://repo.msys2.org/msys/x86_64/$($parts[0])-$($parts[1])-x86_64.pkg.tar.zst"
    }
  }
  Invoke-MsysDownload "pacman -U --needed --noconfirm $($packageUrls -join ' ')"
}

foreach ($pin in $sourcePins) {
  $path = Join-Path $sources $pin.Name
  if (-not (Test-Path -LiteralPath (Join-Path $path '.git'))) {
    Invoke-Checked git @('clone', '--filter=blob:none', $pin.Url, $path)
  }
  $gitPrefix = Get-RepositoryGitPrefix $path
  Invoke-Checked git ($gitPrefix + @('fetch', '--depth', '1', 'origin', $pin.Commit))
  Invoke-Checked git ($gitPrefix + @('checkout', '--detach', $pin.Commit))
  Invoke-Checked git ($gitPrefix + @('submodule', 'update', '--init', '--recursive'))
}

$libime = Join-Path $sources 'libime'
$chinese = Join-Path $sources 'fcitx5-chinese-addons'
$rime = Join-Path $sources 'fcitx5-rime'
$lua = Join-Path $sources 'fcitx5-lua'
$unikey = Join-Path $sources 'fcitx5-unikey'
$fcitx = Join-Path $sources 'fcitx5'
$librime = Join-Path $sources 'librime'
Apply-PinnedPatch $fcitx `
  (Join-Path $repoRoot 'third_party/patches/fcitx5-windows-core-portability.patch')
Apply-PinnedPatch $fcitx `
  (Join-Path $repoRoot 'third_party/patches/fcitx5-windows-user-data-root.patch')
Apply-PinnedPatch $fcitx `
  (Join-Path $repoRoot 'third_party/patches/fcitx5-windows-share-input-state.patch')
Apply-PinnedPatch $fcitx `
  (Join-Path $repoRoot 'third_party/patches/fcitx5-windows-i18n.patch')
Apply-PinnedPatch $fcitx `
  (Join-Path $repoRoot 'third_party/patches/fcitx5-windows-unload-addon.patch')
Apply-PinnedPatch $libime `
  (Join-Path $repoRoot 'third_party/patches/libime-windows-model-dirs.patch')
Apply-PinnedPatch $chinese `
  (Join-Path $repoRoot 'third_party/patches/fcitx5-chinese-addons-msys2-clang-libcxx.patch')
Apply-PinnedPatch $chinese `
  (Join-Path $repoRoot 'third_party/patches/fcitx5-chinese-addons-windows-defaults.patch')
Apply-PinnedPatch $rime `
  (Join-Path $repoRoot 'third_party/patches/fcitx5-rime-windows-paths.patch')
# A Shift tap (the default toggle) leaves Rime the way it leaves Fcitx's own
# pinyin and Weasel: the typed letters are committed, not the first candidate.
Apply-PinnedPatch $rime `
  (Join-Path $repoRoot 'third_party/patches/fcitx5-rime-windows-switch-commit-raw.patch')
# Setting the default scheme in Settings takes effect at once, whichever scheme
# was picked last.
Apply-PinnedPatch $rime `
  (Join-Path $repoRoot 'third_party/patches/fcitx5-rime-windows-default-schema.patch')
# Rime's switches (simplified or traditional, width, punctuation) have shortcuts
# and stay as the user set them, however they were changed.
# Deploying and syncing say when they start and end, also when Rime starts them
# by itself.
Apply-PinnedPatch $rime `
  (Join-Path $repoRoot 'third_party/patches/fcitx5-rime-windows-remember-switches.patch')
Apply-PinnedPatch $lua `
  (Join-Path $repoRoot 'third_party/patches/fcitx5-lua-windows-lua54.patch')
Apply-PinnedPatch $librime `
  (Join-Path $repoRoot 'third_party/patches/librime-msys2-clang-windows.patch')
# A scheme's script may ask Lua to collect on every key; that is honoured once
# in two seconds, so typing does not pay for it key by key.
Apply-PinnedPatch (Join-Path $sources 'librime-lua') `
  (Join-Path $repoRoot 'third_party/patches/librime-lua-script-gc.patch')
Apply-PinnedPatch $unikey `
  (Join-Path $repoRoot 'third_party/patches/fcitx5-unikey-disable-test-frontend.patch')
Apply-PinnedPatch $unikey `
  (Join-Path $repoRoot 'third_party/patches/fcitx5-unikey-static-linkage.patch')
foreach ($plugin in @('librime-lua', 'librime-octagram', 'librime-proto', 'librime-predict', 'librime-js-plugin')) {
  Ensure-PluginJunction (Join-Path $librime "plugins/$plugin") `
    (Join-Path $sources $plugin)
}

$msysRepo = Convert-ToMsysPath $repoRoot
$msysSources = Convert-ToMsysPath $sources
$msysStage = Convert-ToMsysPath $stage
$msysBuild = Convert-ToMsysPath $buildRoot
$common = "-G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX='$msysStage'"
Invoke-Msys "cmake -S '$msysSources/fcitx5' -B '$msysBuild/fcitx5-core' $common -DCMAKE_CXX_FLAGS=-fexperimental-library -DENABLE_DBUS=OFF -DENABLE_X11=OFF -DENABLE_WAYLAND=OFF -DENABLE_KEYBOARD=OFF -DENABLE_SERVER=OFF -DENABLE_TEST=OFF -DENABLE_TESTING_ADDONS=OFF -DBUILD_SPELL_DICT=ON -DENABLE_DOC=OFF -DENABLE_LIBUUID=OFF -DENABLE_ENCHANT=OFF -DENABLE_EMOJI=OFF -DENABLE_XDGAUTOSTART=OFF; cmake --build '$msysBuild/fcitx5-core' --parallel; cmake --install '$msysBuild/fcitx5-core' --strip"
Invoke-Msys "PATH='$msysBuild/libime/bin:$msysStage/bin:/clang64/bin:/usr/bin:`$PATH' cmake -S '$msysSources/libime' -B '$msysBuild/libime' $common -DCMAKE_PREFIX_PATH='$msysStage' -DENABLE_TEST=OFF -DENABLE_DOC=OFF; PATH='$msysBuild/libime/bin:$msysStage/bin:/clang64/bin:/usr/bin:`$PATH' cmake --build '$msysBuild/libime' --parallel; cmake --install '$msysBuild/libime' --strip"
foreach ($tool in @('libime_pinyindict', 'libime_tabledict', 'libime_slm_build_binary',
    'libime_prediction', 'libime_history', 'libime_migrate_fcitx4_table',
    'libime_migrate_fcitx4_pinyin')) {
  $withExtension = Join-Path $stage "bin/$tool.exe"
  $withoutExtension = Join-Path $stage "bin/$tool"
  if ((Test-Path -LiteralPath $withExtension -PathType Leaf) -and
      -not (Test-Path -LiteralPath $withoutExtension)) {
    Copy-Item -LiteralPath $withExtension -Destination $withoutExtension
  }
}
Invoke-Msys "cmake -S '$msysSources/fcitx5-chinese-addons' -B '$msysBuild/fcitx5-chinese-addons' $common -DCMAKE_PREFIX_PATH='$msysStage' -DENABLE_TEST=OFF -DENABLE_GUI=OFF -DENABLE_BROWSER=OFF -DENABLE_CLOUDPINYIN=OFF -DENABLE_OPENCC=OFF; cmake --build '$msysBuild/fcitx5-chinese-addons' --parallel; cmake --install '$msysBuild/fcitx5-chinese-addons' --strip"
Invoke-Msys "cmake -S '$msysSources/librime' -B '$msysBuild/librime' $common -DCMAKE_PREFIX_PATH='$msysStage;/clang64' -DCMAKE_DLL_NAME_WITH_SOVERSION=ON -DBUILD_TEST=OFF -DENABLE_LOGGING=OFF -DLUA_VERSION=lua5.4; cmake --build '$msysBuild/librime' --parallel; cmake --install '$msysBuild/librime' --strip"
foreach ($rimeDll in @(Get-ChildItem -LiteralPath (Join-Path $stage 'bin') -Filter 'librime*.dll' -File)) {
  Write-Host ('rime-dll name={0} kib={1}' -f $rimeDll.Name, [Math]::Round($rimeDll.Length / 1KB))
}
Invoke-Msys "cmake -S '$msysSources/fcitx5-rime' -B '$msysBuild/fcitx5-rime' $common -DCMAKE_PREFIX_PATH='$msysStage;/clang64' -DRIME_DATA_DIR='$msysStage/share/rime-data'; cmake --build '$msysBuild/fcitx5-rime' --parallel; cmake --install '$msysBuild/fcitx5-rime' --strip"
Invoke-Msys "cmake -S '$msysSources/fcitx5-lua' -B '$msysBuild/fcitx5-lua' $common -DCMAKE_PREFIX_PATH='$msysStage;/clang64' -DUSE_DLOPEN=OFF -DENABLE_TEST=OFF; cmake --build '$msysBuild/fcitx5-lua' --parallel; cmake --install '$msysBuild/fcitx5-lua' --strip"
Invoke-Msys "cmake -S '$msysSources/fcitx5-unikey' -B '$msysBuild/fcitx5-unikey' $common -DCMAKE_PREFIX_PATH='$msysStage;/clang64' -DENABLE_TEST=OFF -DENABLE_QT=OFF; cmake --build '$msysBuild/fcitx5-unikey' --parallel; cmake --install '$msysBuild/fcitx5-unikey' --strip"
Invoke-Msys "cmake -S '$msysRepo/native-engine' -B '$msysBuild/native-engine' $common -DCMAKE_PREFIX_PATH='$msysStage' -DFCITX_RELEASE_CHANNEL=$Channel -DFCITX_PRODUCT_VERSION=$Version; cmake --build '$msysBuild/native-engine' --parallel; cmake --install '$msysBuild/native-engine' --strip"

$runtimeDlls = @('libc++.dll', 'libzstd.dll', 'libdl.dll', 'libintl-8.dll',
  'libwinpthread-1.dll', 'libuv-1.dll', 'libiconv-2.dll',
  'libyaml-cpp.dll', 'libleveldb.dll', 'libmarisa-0.dll',
  'libopencc-1.3.dll', 'lua54.dll', 'libcapnp.dll', 'libkj.dll', 'libunwind.dll')
foreach ($dll in $runtimeDlls) {
  Copy-Item -LiteralPath (Join-Path $toolchain "clang64/bin/$dll") `
    -Destination (Join-Path $stage 'bin') -Force
}
$rimeDataSource = Join-Path $sources 'rime-frost'
$rimeDataDestination = Join-Path $stage 'share/rime-data'
$openccSource = Join-Path $toolchain 'clang64/share/opencc'
$openccDestination = Join-Path $stage 'share/opencc'
New-Item -ItemType Directory -Force -Path $rimeDataDestination, $openccDestination | Out-Null
# Only fcitx5-rime's own fcitx5.yaml stays; the rest of the shared Rime data
# is rime-frost, so no scheme of MSYS2's rime-data packages ships.
Get-ChildItem -LiteralPath $rimeDataDestination -Force |
  Where-Object { $_.Name -ne 'fcitx5.yaml' } |
  Remove-Item -Recurse -Force
# What Rime reads: scheme files at the top and in the dictionary, Lua and
# OpenCC folders. Documentation, build scripts, the extra word lists under
# others/ and the unused Tencent list are left out.
$rimeDataExtensions = @('.yaml', '.txt', '.gram', '.lua', '.json', '.ocd', '.ocd2')
$rimeDataSkipped = @('.git', '.github', 'others', 'scripts', 'docs')
$rimeDataSourceRoot = [IO.Path]::GetFullPath($rimeDataSource).TrimEnd('\') + '\'
Get-ChildItem -LiteralPath $rimeDataSource -Recurse -File -Force |
  Where-Object {
    $relative = $_.FullName.Substring($rimeDataSourceRoot.Length)
    $top = $relative.Split('\')[0]
    $rimeDataExtensions -contains $_.Extension.ToLowerInvariant() -and
      $rimeDataSkipped -notcontains $top -and
      # The Tencent word list is off in rime_frost.dict.yaml.
      $relative -ne 'cn_dicts\tencent.dict.yaml' -and
      -not $_.Name.StartsWith('.')
  } |
  ForEach-Object {
    $relative = $_.FullName.Substring($rimeDataSourceRoot.Length)
    $target = Join-Path $rimeDataDestination $relative
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $target) | Out-Null
    Copy-Item -LiteralPath $_.FullName -Destination $target -Force
  }
Copy-Item -LiteralPath (Join-Path $rimeDataSource 'LICENSE') `
  -Destination (Join-Path $rimeDataDestination 'LICENSE.rime-frost.txt') -Force
# librime-js is compiled into the Rime library together with quickjs-ng; their
# license texts go beside the script type declarations it installs.
$rimeJsShare = Join-Path $stage 'share/rime-js'
New-Item -ItemType Directory -Force -Path $rimeJsShare | Out-Null
Copy-Item -LiteralPath (Join-Path $sources 'librime-js-plugin/LICENSE') `
  -Destination (Join-Path $rimeJsShare 'LICENSE.librime-js.txt') -Force
Copy-Item -LiteralPath (Join-Path $sources 'librime-js-plugin/deps/quickjs-ng/LICENSE') `
  -Destination (Join-Path $rimeJsShare 'LICENSE.quickjs-ng.txt') -Force
Get-ChildItem -LiteralPath $openccSource -Force |
  Copy-Item -Destination $openccDestination -Recurse -Force
foreach ($requiredRimeFile in @('default.yaml', 'rime_frost.schema.yaml',
    'rime_frost.dict.yaml', 'cn_dicts/base.dict.yaml', 'lua/date_translator.lua',
    'essay.txt', 'fcitx5.yaml')) {
  if (-not (Test-Path -LiteralPath (Join-Path $rimeDataDestination $requiredRimeFile) `
      -PathType Leaf)) {
    throw "Incomplete staged Rime data: missing $requiredRimeFile"
  }
}
# rime-frost switches on twelve schemes; Rime compiles every one of them on
# the first start. Only the full-pinyin scheme starts enabled here. The others
# stay installed and are switched on from the Rime page of Settings.
$rimeDefaultPath = Join-Path $rimeDataDestination 'default.yaml'
$rimeDefaultLines = [IO.File]::ReadAllLines($rimeDefaultPath)
$keptSchemas = 0
$inSchemaList = $false
$rimeDefaultTrimmed = foreach ($line in $rimeDefaultLines) {
  if ($line -match '^schema_list:') { $inSchemaList = $true; $line; continue }
  if ($inSchemaList -and $line -match '^\S') { $inSchemaList = $false }
  if ($inSchemaList -and $line -match '^\s*-\s*schema:\s*(\S+)') {
    if ($Matches[1] -eq 'rime_frost') { $keptSchemas++; $line }
    continue
  }
  $line
}
if ($keptSchemas -ne 1) { throw 'The shipped Rime default.yaml does not enable rime_frost exactly once.' }
[IO.File]::WriteAllLines($rimeDefaultPath, $rimeDefaultTrimmed, [Text.UTF8Encoding]::new($false))
$defaultSchema = Select-String -LiteralPath (Join-Path $rimeDataDestination 'default.yaml') `
  -Pattern '^\s*-\s*schema:\s*(\S+)' | Select-Object -First 1
if (-not $defaultSchema -or $defaultSchema.Matches[0].Groups[1].Value -ne 'rime_frost') {
  throw 'The shipped Rime default.yaml does not start with rime_frost.'
}
Assert-Pins
