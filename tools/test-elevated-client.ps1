[CmdletBinding()]
param(
  [Parameter(Mandatory)] [string] $TestClient,
  [Parameter(Mandatory)] [string] $Engine,
  [Parameter(Mandatory)] [string] $RuntimeRoot
)

# Types in an app run as administrator while the engine has standard rights,
# as on a desktop with User Account Control. The CI account always holds full
# rights (also through runas /trustlevel), so a temporary administrator logs
# on: Windows starts its programs with standard rights and elevates on request.

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') {
  Write-Host 'Skipped elevated-client: it creates a temporary administrator, on CI only.'
  return
}

$mediumLabel = 'S-1-16-8192'
$highLabel = 'S-1-16-12288'
$work = Join-Path $env:SystemDrive ('fcitx-elevated-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
$name = 'fcitxtest'
$password = 'P1!' + [guid]::NewGuid().ToString('N').Substring(0, 9)
New-Item -ItemType Directory -Path $work | Out-Null

$common = @"
`$ErrorActionPreference = 'Stop'
`$env:TEMP = '$work'
`$env:TMP = '$work'
`$env:FCITX_USER_DATA_ROOT = '$work\data'
`$env:FCITX5_RELEASE_GENERATION = '$env:FCITX5_RELEASE_GENERATION'
`$env:FCITX5_TEST_NAMESPACE = 'engine-e2e-elevated'
function Assert-Label([string] `$Label) {
  if (-not (whoami.exe /groups | Select-String -SimpleMatch `$Label -Quiet)) {
    throw "`$PSCommandPath does not run at integrity level `$Label."
  }
}
"@
Set-Content -LiteralPath "$work\client.ps1" -Encoding utf8BOM -Value ($common + @"

try {
  Assert-Label '$highLabel'
  `$ErrorActionPreference = 'Continue'
  & '$TestClient' '$Engine' --elevated-client *> '$work\client.log'
  `$result = "exit `$LASTEXITCODE"
} catch { `$result = "`$_" }
Set-Content -LiteralPath '$work\client-result.txt' -Value `$result
"@)
Set-Content -LiteralPath "$work\desktop.ps1" -Encoding utf8BOM -Value ($common + @"

`$engine = `$null
try {
  Assert-Label '$mediumLabel'
  `$engine = Start-Process -FilePath '$Engine' -PassThru -WindowStyle Hidden -RedirectStandardError '$work\engine.log'
  Start-Process powershell.exe -Verb RunAs -WindowStyle Hidden -Wait -ArgumentList '-NoProfile -ExecutionPolicy Bypass -File $work\client.ps1'
  `$result = if (`$engine.HasExited) { 'the engine exited' } else { 'ok' }
} catch { `$result = "`$_" } finally {
  if (`$engine -and -not `$engine.HasExited) { `$engine.Kill() }
}
Set-Content -LiteralPath '$work\desktop-result.txt' -Value `$result
"@)

function Get-Log([string] $File) {
  $path = Join-Path $work $File
  if (Test-Path -LiteralPath $path) { "$(Get-Content -LiteralPath $path -Raw)".Trim() } else { 'none' }
}

try {
  New-Item -ItemType Directory -Path "$work\data" | Out-Null
  $credential = [pscredential]::new($name, (ConvertTo-SecureString $password -AsPlainText -Force))
  New-LocalUser -Name $name -Password $credential.Password | Out-Null
  Add-LocalGroupMember -SID 'S-1-5-32-544' -Member $name
  $sid = (Get-LocalUser -Name $name).SID.Value
  & icacls.exe $work /grant "*${sid}:(OI)(CI)F" /Q | Out-Null
  if ($LASTEXITCODE -ne 0) { throw 'Could not grant the test account its data.' }
  foreach ($path in @($RuntimeRoot, (Split-Path -Parent $TestClient))) {
    & icacls.exe $path /grant "*${sid}:(OI)(CI)RX" /Q | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "Could not let the test account read $path." }
  }

  Start-Process powershell.exe -Credential $credential -LoadUserProfile -WorkingDirectory $work `
    -ArgumentList "-NoProfile -ExecutionPolicy Bypass -File $work\desktop.ps1"
  $deadline = [DateTime]::UtcNow.AddSeconds(90)
  while (-not (Test-Path -LiteralPath "$work\desktop-result.txt") -and [DateTime]::UtcNow -lt $deadline) {
    Start-Sleep -Milliseconds 250
  }
  Start-Sleep -Milliseconds 250
  $desktop = Get-Log 'desktop-result.txt'
  $client = Get-Log 'client-result.txt'
  if ($desktop -ne 'ok' -or $client -ne 'exit 0') {
    Write-Host "client output: $(Get-Log 'client.log')"
    Write-Host "engine output: $(Get-Log 'engine.log')"
    throw "Typing in an elevated app failed: desktop=$desktop client=$client"
  }
  Write-Host 'elevated-client: a standard-rights engine served an app run as administrator'
} finally {
  if (Get-LocalUser -Name $name -ErrorAction SilentlyContinue) { Remove-LocalUser -Name $name }
  Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
}
