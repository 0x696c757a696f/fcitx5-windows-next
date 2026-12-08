[CmdletBinding()]
param(
  [Parameter(Mandatory)] [string] $Root
)

# Writes data-pack.txt at the package root: every file under lib and share
# except libraries (dictionaries, language models, Rime data, ...) with its
# size and SHA-256. These files rarely change between releases. The online
# installer compares the list with what is already installed and downloads
# the data pack only when something differs; fcitx5-updater
# --check-data-pack / --complete-data-pack read the same list.

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$Root = [IO.Path]::GetFullPath($Root)
$entries = [Collections.Generic.List[object]]::new()
foreach ($directory in @('lib', 'share')) {
  $path = Join-Path $Root $directory
  if (-not (Test-Path -LiteralPath $path -PathType Container)) { continue }
  foreach ($file in Get-ChildItem -LiteralPath $path -File -Recurse) {
    if ($file.Extension -ieq '.dll') { continue }
    $relative = [IO.Path]::GetRelativePath($Root, $file.FullName).Replace('\', '/')
    $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    $entries.Add([pscustomobject]@{
        Key = $relative.ToLowerInvariant()
        Line = "$hash`t$($file.Length)`t$relative"
      })
  }
}
if ($entries.Count -eq 0) { throw "No data files under $Root\lib or $Root\share." }
# fcitx5-updater requires the order of lower-cased paths compared byte by byte.
$keys = [string[]]@($entries | ForEach-Object Key)
$lines = [string[]]@($entries | ForEach-Object Line)
[Array]::Sort($keys, $lines, [StringComparer]::Ordinal)
for ($index = 1; $index -lt $keys.Count; $index++) {
  if ($keys[$index - 1] -eq $keys[$index]) { throw "Data files collide on Windows: $($keys[$index])" }
}
$text = "fcitx5-data-pack 1`n" + (($lines -join "`n") + "`n")
$listPath = Join-Path $Root 'data-pack.txt'
[IO.File]::WriteAllText($listPath, $text, [Text.UTF8Encoding]::new($false))
$bytes = ($entries | ForEach-Object { [long](($_.Line -split "`t")[1]) } | Measure-Object -Sum).Sum
Write-Host ('Data pack list: {0} files, {1:N1} MiB' -f $entries.Count, ($bytes / 1MB))
