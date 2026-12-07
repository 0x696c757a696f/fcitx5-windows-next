[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$rustRoot = Join-Path $repoRoot 'out/toolchains/rust'
$rustupHome = Join-Path $rustRoot 'rustup-home'
$cargoHome = Join-Path $rustRoot 'cargo-home'
$toolchain = '1.100.1-x86_64-pc-windows-msvc'
$targets = @(
  'x86_64-pc-windows-msvc',
  'i686-pc-windows-msvc',
  'aarch64-pc-windows-msvc'
)

# huacnlee/cargo (https://huacnlee.github.io/cargo/): a drop-in Cargo fork
# whose build units live in CARGO_HOME/targets, shared by every worktree of
# this repository and trimmed to a size limit automatically. Final artifacts
# always land in <repo>/target. Pinned by version and SHA-256; its own daily
# self-update is turned off so the binary only changes with this pin.
$sharedCargoVersion = '0.103.0-2'
$sharedCargoArchiveSha256 = '08a4ee20632364c124eba82358d3cc22d5ebe8c107050f40687987615e3f4fdf'
$sharedCargoExeSha256 = '809ace88b4360af87a94b3e9c9cc0f45ebda715aca0b814fbfd3033879197aa2'

function Invoke-RustupRetry {
  param(
    [Parameter(Mandatory)] [string[]] $Arguments
  )

  $maximumAttempts = 4
  for ($attempt = 1; $attempt -le $maximumAttempts; ++$attempt) {
    & $script:RustupCommand @Arguments
    if ($LASTEXITCODE -eq 0) {
      return
    }

    $downloads = Join-Path $rustupHome 'downloads'
    if (Test-Path -LiteralPath $downloads) {
      Get-ChildItem -LiteralPath $downloads -File -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -eq 'downloaded' -or $_.Name.EndsWith('.partial') } |
        Remove-Item -Force -ErrorAction SilentlyContinue
    }

    if ($attempt -eq $maximumAttempts) {
      throw "rustup failed after $maximumAttempts attempts: rustup $($Arguments -join ' ')"
    }

    Start-Sleep -Seconds ([Math]::Min(30, 5 * $attempt))
  }
}

function Test-SharedCargoRequested {
  $requested = $env:FCITX_SHARED_CARGO
  if ([string]::IsNullOrWhiteSpace($requested)) {
    # CI keeps the stock Cargo: a fresh runner has no other worktree to
    # share with, and release artifacts stay on the upstream toolchain.
    return -not ($env:CI -eq 'true' -or $env:GITHUB_ACTIONS -eq 'true')
  }
  if ($requested -eq '1') { return $true }
  if ($requested -eq '0') { return $false }
  throw "FCITX_SHARED_CARGO must be 0, 1 or empty; found '$requested'."
}

function Test-SharedCargoBinary([string] $Path) {
  if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
    return $false
  }
  [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($Path)).Contains('huacnlee/cargo')
}

function Get-Sha256([string] $Path) {
  (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Install-SharedCargo([string] $CargoExe, [string] $Backup) {
  if ((Test-Path -LiteralPath $CargoExe -PathType Leaf) -and
      (Get-Sha256 $CargoExe) -eq $sharedCargoExeSha256) {
    return
  }

  $asset = "cargo-$sharedCargoVersion-x86_64-pc-windows-msvc.zip"
  $uri = "https://github.com/huacnlee/cargo/releases/download/v$sharedCargoVersion/$asset"
  $work = Join-Path $rustRoot "downloads/shared-cargo-$PID"
  New-Item -ItemType Directory -Force -Path $work | Out-Null
  try {
    $archive = Join-Path $work $asset
    $maximumAttempts = 4
    for ($attempt = 1; $attempt -le $maximumAttempts; ++$attempt) {
      try {
        Invoke-WebRequest -UseBasicParsing -Uri $uri -OutFile $archive
        break
      } catch {
        if ($attempt -eq $maximumAttempts) {
          throw "Downloading $uri failed after $maximumAttempts attempts: $($_.Exception.Message)"
        }
        Start-Sleep -Seconds ([Math]::Min(30, 5 * $attempt))
      }
    }
    if ((Get-Sha256 $archive) -ne $sharedCargoArchiveSha256) {
      throw "Checksum mismatch for $asset; nothing was installed."
    }
    $unpacked = Join-Path $work 'unpacked'
    Expand-Archive -LiteralPath $archive -DestinationPath $unpacked
    $binary = Join-Path $unpacked 'cargo.exe'
    if (-not (Test-Path -LiteralPath $binary -PathType Leaf) -or
        (Get-Sha256 $binary) -ne $sharedCargoExeSha256) {
      throw "Unexpected cargo.exe in $asset; nothing was installed."
    }

    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $CargoExe) | Out-Null
    if ((Test-Path -LiteralPath $CargoExe -PathType Leaf) -and
        -not (Test-SharedCargoBinary $CargoExe) -and
        -not (Test-Path -LiteralPath $Backup)) {
      Copy-Item -LiteralPath $CargoExe -Destination $Backup
    }
    # cargo.exe may be a hard link to rustup.exe: copying onto it would
    # overwrite rustup, so stage the file and rename it into place.
    $staged = "$CargoExe.staged-$PID"
    Copy-Item -LiteralPath $binary -Destination $staged
    try {
      Move-Item -LiteralPath $staged -Destination $CargoExe -Force
    } finally {
      Remove-Item -LiteralPath $staged -Force -ErrorAction SilentlyContinue
    }
    Write-Host "Installed huacnlee/cargo $sharedCargoVersion at $CargoExe"
  } finally {
    Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
  }
}

function Uninstall-SharedCargo([string] $CargoExe, [string] $Backup) {
  if (-not (Test-SharedCargoBinary $CargoExe)) {
    return
  }
  $rustupExe = Join-Path (Split-Path -Parent $CargoExe) 'rustup.exe'
  if ((Test-Path -LiteralPath $Backup -PathType Leaf) -and -not (Test-SharedCargoBinary $Backup)) {
    Move-Item -LiteralPath $Backup -Destination $CargoExe -Force
  } elseif ((Test-Path -LiteralPath $rustupExe -PathType Leaf) -and
            -not (Test-SharedCargoBinary $rustupExe)) {
    # rustup proxies are copies of rustup.exe that dispatch on their name.
    $staged = "$CargoExe.staged-$PID"
    Copy-Item -LiteralPath $rustupExe -Destination $staged
    Move-Item -LiteralPath $staged -Destination $CargoExe -Force
  } else {
    Remove-Item -LiteralPath $CargoExe -Force
  }
  Write-Host "Restored the stock Cargo at $CargoExe"
}

New-Item -ItemType Directory -Force -Path $rustupHome, $cargoHome | Out-Null
$env:RUSTUP_HOME = $rustupHome
$env:CARGO_HOME = $cargoHome
$env:RUSTUP_INIT_SKIP_PATH_CHECK = 'yes'
$env:RUSTUP_IO_THREADS = '1'

$repoRustup = Join-Path $cargoHome 'bin/rustup.exe'
$rustup = if (Test-Path -LiteralPath $repoRustup -PathType Leaf) {
  $repoRustup
} else {
  $command = Get-Command rustup -ErrorAction SilentlyContinue
  if ($command) { $command.Source } else { $null }
}
if (-not $rustup) {
  throw 'rustup is required to prepare the pinned Rust toolchain.'
}
$script:RustupCommand = $rustup

Invoke-RustupRetry -Arguments @('toolchain', 'install', $toolchain, '--profile', 'minimal',
  '--component', 'rustfmt', '--component', 'clippy', '--no-self-update')

foreach ($target in $targets) {
  Invoke-RustupRetry -Arguments @('target', 'add', $target, '--toolchain', $toolchain)
}

Write-Host "Pinned Rust toolchain verified: $toolchain"

$cargoExe = Join-Path $cargoHome 'bin/cargo.exe'
$rustupCargoBackup = Join-Path $cargoHome 'bin/cargo.rustup.exe'
if (Test-SharedCargoRequested) {
  Install-SharedCargo -CargoExe $cargoExe -Backup $rustupCargoBackup
  # The fork ignores CARGO_TARGET_DIR (with a warning) and always uses
  # <repo>/target; the build scripts read FCITX_SHARED_CARGO_ACTIVE.
  Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
  $env:CARGO_FORK_AUTO_UPDATE = '0'
  $env:FCITX_SHARED_CARGO_ACTIVE = '1'
  Write-Host "Cargo: huacnlee/cargo $sharedCargoVersion (shared build directory, artifacts in $(Join-Path $repoRoot 'target'))"
} else {
  Uninstall-SharedCargo -CargoExe $cargoExe -Backup $rustupCargoBackup
  Remove-Item Env:FCITX_SHARED_CARGO_ACTIVE -ErrorAction SilentlyContinue
}
