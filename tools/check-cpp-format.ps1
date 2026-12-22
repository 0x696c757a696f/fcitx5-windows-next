[CmdletBinding()]
param(
  [switch]$Fix
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# Checks that the product's C++ follows .clang-format, using the pinned LLVM so that every
# machine agrees on the result. -Fix rewrites the files instead of reporting them.
$repoRoot = [System.IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot))
$clangFormat = Get-Command clang-format -ErrorAction SilentlyContinue | Select-Object -First 1
if ($clangFormat) {
  $clangFormat = $clangFormat.Source
} else {
  $clangFormat = Get-ChildItem -Path (Join-Path $repoRoot 'out/toolchains/fast') -Filter 'clang-format.exe' `
    -Recurse -File -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty FullName
}
if (-not $clangFormat) {
  throw 'clang-format was not found. Run tools/prepare-fast-toolchain.ps1 first.'
}

Push-Location $repoRoot
try {
  $files = @(& git ls-files -- 'src/*.cpp' 'src/*.h' 'protocol/*.h' 'tests/*.cpp' 'tests/*.h')
  if ($LASTEXITCODE -ne 0) { throw 'git ls-files failed.' }
  if ($files.Count -eq 0) { throw 'No C++ sources were found.' }
  if ($Fix) {
    & $clangFormat -i --style=file @files
    if ($LASTEXITCODE -ne 0) { throw 'clang-format failed.' }
    Write-Host "Formatted $($files.Count) C++ files."
    return
  }
  & $clangFormat --dry-run --Werror --style=file @files
  if ($LASTEXITCODE -ne 0) {
    throw 'C++ formatting differs from .clang-format. Run tools/check-cpp-format.ps1 -Fix.'
  }
  Write-Host "C++ format check passed for $($files.Count) files."
} finally {
  Pop-Location
}
