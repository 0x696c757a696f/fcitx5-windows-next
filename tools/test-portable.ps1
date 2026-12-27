[CmdletBinding()]
param(
  [string] $Version = '0.1.0',
  [string] $Channel = 'stable'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$repoRoot = [IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot))
$outRoot = [IO.Path]::GetFullPath((Join-Path $repoRoot 'out'))
$artifactSuffix = if ($Channel -eq 'stable') { '' } else { "-$Channel" }
$zip = Join-Path $outRoot "package/artifacts/fcitx5-windows-$Version$artifactSuffix-portable.zip"
if (-not (Test-Path -LiteralPath $zip -PathType Leaf)) { throw "Missing portable ZIP: $zip" }

$smokeRoot = Join-Path $outRoot ('portable-smoke-' + [guid]::NewGuid().ToString('N'))
$first = Join-Path $smokeRoot 'location-a'
$second = Join-Path $smokeRoot 'location-b'
$configMarker = $null
$dictionaryMarker = "# irreplaceable-rime-user-data`n"
New-Item -ItemType Directory -Path $first, $second -Force | Out-Null

function Stop-PortableSmokeProcesses {
  param([Parameter(Mandatory)] [string] $Root)
  $resolvedRoot = [IO.Path]::GetFullPath($Root).TrimEnd('\') + '\'
  $allowedNames = @(
    'Start Fcitx5.exe',
    'Fcitx5 Settings.exe',
    'Unregister Fcitx5.exe',
    'fcitx5-launcher.exe',
    'fcitx5-ui.exe',
    'fcitx5-engine.exe',
    'fcitx5-config.exe',
    'fcitx5-control.exe'
  )
  Get-CimInstance Win32_Process |
    Where-Object {
      $_.ExecutablePath -and
      $allowedNames -contains [IO.Path]::GetFileName($_.ExecutablePath) -and
      [IO.Path]::GetFullPath($_.ExecutablePath).StartsWith(
        $resolvedRoot, [StringComparison]::OrdinalIgnoreCase)
    } |
    ForEach-Object {
      try {
        $process = Get-Process -Id $_.ProcessId -ErrorAction Stop
        Stop-Process -InputObject $process -Force -ErrorAction Stop
      } catch {
        Write-Warning "Failed to stop portable smoke process $($_.ProcessId): $($_.Exception.Message)"
      }
    }
}

function Test-PackageOutputWritable {
  $packageRoot = Join-Path $outRoot 'package'
  if (-not (Test-Path -LiteralPath $packageRoot -PathType Container)) { return }
  $probe = Join-Path $packageRoot ('.portable-smoke-write-probe-' + [guid]::NewGuid().ToString('N'))
  [IO.File]::WriteAllText($probe, "probe`n", [Text.UTF8Encoding]::new($false))
  Remove-Item -LiteralPath $probe -Force
}

try {
  Expand-Archive -LiteralPath $zip -DestinationPath $first
  $app = Join-Path $first 'Fcitx5'
  $manifest = Get-Content -LiteralPath (Join-Path $app 'manifest.json') -Raw |
    ConvertFrom-Json
  # Control fetches the plugin repository of the release it reports; a binary
  # that still reports the placeholder version reads a stale, expired index.
  $reportedVersion = (& (Join-Path $app 'bin/fcitx5-control.exe') --version | Out-String).Trim()
  if ($LASTEXITCODE -ne 0 -or $reportedVersion -ne $Version) {
    throw "fcitx5-control.exe reports version '$reportedVersion', expected '$Version'."
  }
  $entryPointHashes = @{}
  foreach ($location in @('first', 'moved')) {
    foreach ($entry in @('Start Fcitx5.exe', 'Fcitx5 Settings.exe',
                         'Unregister Fcitx5.exe')) {
      $entryPath = Join-Path $app $entry
      if (-not (Test-Path -LiteralPath $entryPath -PathType Leaf)) {
        throw "Missing portable entry point at $location location: $entry"
      }
      $entryHash = (Get-FileHash -LiteralPath $entryPath -Algorithm SHA256).Hash
      if ($location -eq 'first') {
        $entryPointHashes[$entry] = $entryHash
        $manifestFile = @($manifest.files | Where-Object path -eq $entry)
        if ($manifestFile.Count -ne 1 -or $manifestFile[0].sha256 -ne $entryHash.ToLowerInvariant()) {
          throw "Portable manifest hash does not match entry point: $entry"
        }
      } elseif ($entryPointHashes[$entry] -ne $entryHash) {
        throw "Portable move changed entry point bytes: $entry"
      }
      $entryTest = Start-Process -FilePath $entryPath -ArgumentList '--self-test' `
        -Wait -PassThru -WindowStyle Hidden
      if ($entryTest.ExitCode -ne 0) {
        throw "Portable entry point self-test failed at $location location: $entry"
      }
    }
    if ($location -eq 'first') {
      # The archive ships the runtime payload once; the first start creates
      # the runtime generation from the top-level files.
      $generation = (Get-Content -LiteralPath (Join-Path $app 'current.json') -Raw |
        ConvertFrom-Json).current_generation
      $runtime = Join-Path $app "runtime/$generation"
      if (Test-Path -LiteralPath (Join-Path $app 'runtime')) {
        throw 'Portable ZIP must not ship the runtime generation.'
      }
      $updater = Join-Path $app 'bin/fcitx5-updater.exe'
      foreach ($expected in @('runtime_created=true', 'runtime_created=false')) {
        $output = @(& $updater --materialize-runtime-generation $app)
        if ($LASTEXITCODE -ne 0 -or $output -notcontains $expected) {
          throw "Portable runtime materialization failed: expected $expected, got $($output -join ' ')"
        }
      }
      foreach ($relative in @('bin/fcitx5-engine.exe', 'bin/fcitx5-ui.exe',
                              'lib/libime/zh_CN.lm', 'portable.flag')) {
        $source = Join-Path $app $relative
        $copy = Join-Path $runtime $relative
        if (-not (Test-Path -LiteralPath $copy -PathType Leaf) -or
            (Get-FileHash -LiteralPath $copy).Hash -ne (Get-FileHash -LiteralPath $source).Hash) {
          throw "Portable runtime generation does not mirror $relative"
        }
      }
    }
    # fcitx5-config.exe is a GUI-subsystem program: `&` would not wait for it.
    $doctor = Start-Process -FilePath (Join-Path $app 'bin/fcitx5-config.exe') -Wait -PassThru `
      -NoNewWindow -ArgumentList @('--config', ('"{0}"' -f (Join-Path $app 'data/config.toml')), 'doctor')
    if ($doctor.ExitCode -ne 0) { throw "Config headless smoke failed at $location location." }
    $status = (& (Join-Path $app 'bin/fcitx5-control.exe') --status) | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw "Control status failed at $location location." }
    $actual = [IO.Path]::GetFullPath($status.data_root.Replace('/', '\')).TrimEnd('\')
    $expected = [IO.Path]::GetFullPath((Join-Path $app 'data')).TrimEnd('\')
    if ($actual -ne $expected) {
      throw "Portable data root mismatch at $location location: $actual != $expected"
    }
    $packageStatus = (& (Join-Path $app 'bin/fcitx5-control.exe') --packages-list) |
      ConvertFrom-Json
    $expectedBundled = @('fcitx5-chinese-addons', 'fcitx5-chttrans', 'fcitx5-lua',
                         'fcitx5-rime', 'librime-js', 'librime-lua')
    $actualBundled = @($packageStatus.packages |
      Where-Object state -eq 'bundled' | ForEach-Object id | Sort-Object)
    if ($packageStatus.repository_available -or
        (Compare-Object $expectedBundled $actualBundled)) {
      throw 'Portable plugin manager did not expose the complete bundled component set.'
    }
    if ($location -eq 'first') {
      $presentationSource = Join-Path $first 'portable-presentation.toml'
      [IO.File]::WriteAllText($presentationSource, @'
format_version = 1
[appearance]
mode = "dark"
theme = "builtin:default"
[candidate]
layout_type = "scroll"
page_size = 6
[fonts.candidate]
families = ["Microsoft YaHei"]
[input_methods]
enabled = ["pinyin", "shuangpin"]
default = "shuangpin"
'@, [Text.UTF8Encoding]::new($false))
      & (Join-Path $app 'bin/fcitx5-control.exe') --apply-config $presentationSource
      if ($LASTEXITCODE -ne 0) { throw 'Portable config apply failed.' }
      # The engine must read the config.toml that Settings and Control write
      # in the portable data directory, not one beside Fcitx's own data.
      # The engine's Fcitx log shares the output; the answer is the JSON line.
      $methodsOutput = @(& (Join-Path $app 'bin/fcitx5-control.exe') --get-input-methods 2>$null)
      $exitCode = $LASTEXITCODE
      $methods = $methodsOutput | Where-Object { "$_".StartsWith('{') } | Select-Object -Last 1 |
        ConvertFrom-Json
      $selected = @($methods.input_methods | Where-Object selected | ForEach-Object id)
      if ($exitCode -ne 0 -or -not $methods -or
          @($methods.input_methods | ForEach-Object id) -notcontains 'shuangpin' -or
          $selected -notcontains 'shuangpin') {
        throw "Portable engine ignored the configured input methods: $($methodsOutput | Select-Object -Last 3)"
      }
      $configMarker = [IO.File]::ReadAllText((Join-Path $app 'data/config.toml'))
      if ($configMarker -notmatch 'mode = "dark"' -or
          $configMarker -notmatch 'layout_type = "scroll"' -or
          $configMarker -notmatch 'page_size = 6' -or
          $configMarker -notmatch '"Microsoft YaHei"') {
        throw 'Portable config did not persist the typed presentation settings.'
      }
      $rimeUser = Join-Path $app 'data/Fcitx5/rime/user.dict.yaml'
      New-Item -ItemType Directory -Force -Path (Split-Path -Parent $rimeUser) | Out-Null
      [IO.File]::WriteAllText($rimeUser, $dictionaryMarker,
        [Text.UTF8Encoding]::new($false))
      $moved = Join-Path $second 'Fcitx5'
      Move-Item -LiteralPath $app -Destination $moved
      $app = $moved
    } else {
      & (Join-Path $app 'bin/fcitx5-control.exe') --validate-config `
        (Join-Path $app 'data/config.toml')
      if ($LASTEXITCODE -ne 0) {
        throw 'Moved portable copy did not reload its saved presentation settings.'
      }
      foreach ($preserved in @(
          [pscustomobject]@{ Path = (Join-Path $app 'data/config.toml'); Text = $configMarker }
          [pscustomobject]@{ Path = (Join-Path $app 'data/Fcitx5/rime/user.dict.yaml'); Text = $dictionaryMarker }
        )) {
        if (-not (Test-Path -LiteralPath $preserved.Path -PathType Leaf) -or
            [IO.File]::ReadAllText($preserved.Path) -ne $preserved.Text) {
          throw "Portable move did not preserve user data: $($preserved.Path)"
        }
      }
      # Simulate extracting a newer portable archive over the existing directory.
      # The release archive contains an empty data directory, never default user files.
      Expand-Archive -LiteralPath $zip -DestinationPath $second -Force
      if ([IO.File]::ReadAllText((Join-Path $app 'data/config.toml')) -ne $configMarker -or
          [IO.File]::ReadAllText((Join-Path $app 'data/Fcitx5/rime/user.dict.yaml')) -ne
            $dictionaryMarker) {
        throw 'Portable upgrade extraction overwrote user configuration or Rime data.'
      }
    }
  }
  Write-Host 'Portable ZIP self-test, move, and user-data-preserving upgrade tests passed.'
} finally {
  Stop-PortableSmokeProcesses -Root $smokeRoot
  $resolved = [IO.Path]::GetFullPath($smokeRoot)
  $prefix = $outRoot.TrimEnd('\') + '\portable-smoke-'
  if ($resolved.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase) -and
      (Test-Path -LiteralPath $resolved)) {
    Remove-Item -LiteralPath $resolved -Recurse -Force
  }
}
Test-PackageOutputWritable
