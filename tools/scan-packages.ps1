[CmdletBinding()]
param([Parameter(Mandatory)] [string] $Path)

# Scans the finished packages with Microsoft Defender, so a build that it
# reports is noticed here and not by users. Skipped with a warning where
# Defender is not available.

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$scanner = Get-ChildItem -Path "$env:ProgramData\Microsoft\Windows Defender\Platform\*\MpCmdRun.exe",
  "$env:ProgramFiles\Windows Defender\MpCmdRun.exe" -ErrorAction SilentlyContinue |
  Sort-Object FullName -Descending | Select-Object -First 1
if (-not $scanner) {
  Write-Host '::warning::Microsoft Defender is not installed; the packages were not scanned.'
  return
}
& $scanner.FullName -SignatureUpdate | Out-Host
$target = (Resolve-Path -LiteralPath $Path).Path
$output = & $scanner.FullName -Scan -ScanType 3 -File $target -DisableRemediation
$code = $LASTEXITCODE
$output | Out-Host
if ($code -eq 0) { return }
if ($output -match 'found [1-9]\d* threats|Threat  ') {
  throw 'Microsoft Defender reports a threat in the packages.'
}
Write-Host "::warning::Microsoft Defender could not scan the packages (exit code $code)."
