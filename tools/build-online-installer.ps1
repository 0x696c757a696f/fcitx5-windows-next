[CmdletBinding()]
param(
  [Parameter(Mandatory)] [string] $StageRoot,
  [Parameter(Mandatory)] [string] $OutputDirectory,
  [Parameter(Mandatory)] [string] $Version,
  [ValidateSet('stable', 'beta', 'nightly')] [string] $Channel = 'stable',
  [Parameter(Mandatory)] [string] $Generation,
  # Where the release publishes the data pack. The online installer downloads
  # it from here only when the installed data differs from data-pack.txt.
  [string] $DownloadBaseUrl = '',
  # Extra ISCC arguments, such as the release signing tool.
  [string[]] $IsccArguments = @()
)

# Builds the two files that let an update skip the large, rarely changing
# data (dictionaries, language models, Rime data):
#   fcitx5-windows-data-<id>.7z      every file data-pack.txt lists
#   fcitx5-windows-<version>-online-installer.exe
#                                    the installer without those files
# The online installer keeps the data already installed when it matches the
# list and downloads the data pack otherwise. <id> is derived from the list,
# so releases with the same data publish a pack of the same name.

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$repoRoot = [IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot))
$StageRoot = [IO.Path]::GetFullPath($StageRoot)
$OutputDirectory = [IO.Path]::GetFullPath($OutputDirectory)
New-Item -ItemType Directory -Force -Path $OutputDirectory | Out-Null

$listPath = Join-Path $StageRoot 'data-pack.txt'
if (-not (Test-Path -LiteralPath $listPath -PathType Leaf)) { throw "The stage has no data-pack.txt: $StageRoot" }
$lines = @([IO.File]::ReadAllLines($listPath) | Where-Object { $_ })
if ($lines.Count -lt 2 -or $lines[0] -ne 'fcitx5-data-pack 1') { throw 'data-pack.txt has an unknown format.' }
$listHash = (Get-FileHash -LiteralPath $listPath -Algorithm SHA256).Hash.ToLowerInvariant()
$packName = "fcitx5-windows-data-$($listHash.Substring(0, 16)).7z"
$packPath = Join-Path $OutputDirectory $packName

$sevenZip = @((Get-Command 7z.exe -ErrorAction SilentlyContinue | ForEach-Object Source),
    (Join-Path $env:ProgramFiles '7-Zip\7z.exe')) |
  Where-Object { $_ -and (Test-Path -LiteralPath $_ -PathType Leaf) } | Select-Object -First 1
if (-not $sevenZip) { throw '7-Zip (7z.exe) is required to build the data pack.' }

$work = Join-Path $OutputDirectory ('online-installer-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $work | Out-Null
try {
  $fileList = Join-Path $work 'files.txt'
  [IO.File]::WriteAllLines($fileList,
    [string[]]@($lines | Select-Object -Skip 1 | ForEach-Object { ($_ -split "`t", 3)[2].Replace('/', '\') }),
    [Text.UTF8Encoding]::new($false))
  # Only this build's data pack may sit next to the installer it belongs to.
  Get-ChildItem -LiteralPath $OutputDirectory -Filter 'fcitx5-windows-data-*.7z' -File |
    Remove-Item -Force
  Push-Location -LiteralPath $StageRoot
  try {
    # LZMA2 like the full installer, so the pack is no larger than the data
    # inside it. Setup extracts it with its built-in .7z support.
    & $sevenZip a -t7z -m0=lzma2 -mx=9 -md=64m -ms=on -mmt=on -bd -bso0 -bsp0 -y -scsUTF-8 $packPath "@$fileList" | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "7-Zip failed with exit code $LASTEXITCODE." }
  } finally {
    Pop-Location
  }
  $packHash = (Get-FileHash -LiteralPath $packPath -Algorithm SHA256).Hash.ToLowerInvariant()
  $packSize = (Get-Item -LiteralPath $packPath).Length

  if ([string]::IsNullOrWhiteSpace($DownloadBaseUrl)) {
    $DownloadBaseUrl = "https://github.com/0x696c757a696f/fcitx5-windows-next/releases/download/v$Version"
  }
  $iscc = Join-Path $repoRoot 'out/toolchains/inno-7.0.2/ISCC.exe'
  $installerOutput = Join-Path $work 'installer'
  New-Item -ItemType Directory -Force -Path $installerOutput | Out-Null
  & $iscc /Q @IsccArguments "/DProductVersion=$Version" "/DReleaseChannel=$Channel" `
    "/DReleaseGeneration=$Generation" "/DStageDir=$StageRoot" "/DArtifactDir=$installerOutput" `
    "/DDataPackFile=$packName" "/DDataPackSha256=$packHash" "/DDataPackSize=$packSize" `
    "/DDataPackUrl=$($DownloadBaseUrl.TrimEnd('/'))/$packName" `
    (Join-Path $repoRoot 'installer/fcitx5-windows.iss') | Out-Host
  if ($LASTEXITCODE -ne 0) { throw 'The online installer did not build.' }
  $suffix = if ($Channel -eq 'stable') { '' } else { "-$Channel" }
  $installerName = "fcitx5-windows-$Version$suffix-online-installer.exe"
  $installerPath = Join-Path $OutputDirectory $installerName
  Copy-Item -LiteralPath (Join-Path $installerOutput $installerName) -Destination $installerPath -Force
} finally {
  Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
}
Write-Host ('{0}: {1:N1} MiB' -f $packName, ($packSize / 1MB))
Write-Host ('{0}: {1:N1} MiB' -f $installerName, ((Get-Item -LiteralPath $installerPath).Length / 1MB))
[pscustomobject]@{ DataPack = $packPath; Installer = $installerPath }
