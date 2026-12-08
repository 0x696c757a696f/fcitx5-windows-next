$ErrorActionPreference = 'Continue'
New-Item -ItemType Directory -Force C:\ev | Out-Null
gh release download v0.1.5 -R $env:GITHUB_REPOSITORY -p 'fcitx5-windows-0.1.5-setup.exe' -D $env:RUNNER_TEMP
$setup = Start-Process "$env:RUNNER_TEMP/fcitx5-windows-0.1.5-setup.exe" -Wait -PassThru `
  -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/NOICONS','/DIR=C:\Fcitx5'
"setup exit=$($setup.ExitCode)"
Get-Process fcitx5* -ErrorAction SilentlyContinue | Stop-Process -Force
$control = 'C:\Fcitx5\bin\fcitx5-control.exe'
$user = 'diaguser'
$profile = "C:\Users\$user"
$data = "$profile\AppData\Local\Fcitx5"
$password = 'Diag-' + [guid]::NewGuid().ToString('N').Substring(0, 12) + '!a'
$secure = ConvertTo-SecureString $password -AsPlainText -Force
New-LocalUser -Name $user -Password $secure -PasswordNeverExpires | Out-Null
Add-LocalGroupMember -Group Users -Member $user -ErrorAction SilentlyContinue
$cred = [pscredential]::new($user, $secure)
New-Item -ItemType Directory -Force C:\t | Out-Null
icacls C:\t /grant "${user}:(OI)(CI)F" /T /Q | Out-Null
$envPrefix = @"
`$env:USERPROFILE = '$profile'; `$env:LOCALAPPDATA = '$profile\AppData\Local'; `$env:APPDATA = '$profile\AppData\Roaming'
`$env:USERNAME = '$user'; `$env:TEMP = 'C:\t'; `$env:TMP = 'C:\t'
"@
function As-User([string] $body, [switch] $NoWait) {
  $file = "C:\t\as-$([guid]::NewGuid().ToString('N')).ps1"
  Set-Content $file ($envPrefix + "`n" + $body)
  $args = @{ FilePath = 'pwsh'; Credential = $cred; LoadUserProfile = $true; PassThru = $true
             ArgumentList = @('-NoProfile', '-File', $file); WorkingDirectory = 'C:\t' }
  if ($NoWait) { return Start-Process @args -WindowStyle Hidden }
  $p = Start-Process @args -RedirectStandardOutput "$file.out" -RedirectStandardError "$file.err"
  $p.WaitForExit()
  Get-Content "$file.out", "$file.err" -ErrorAction SilentlyContinue
}
Copy-Item "$PSScriptRoot\diag-settings-driver.ps1" C:\t\driver.ps1
icacls C:\ev /grant "${user}:(OI)(CI)F" /T /Q | Out-Null
As-User @"
& '$control' --packages-refresh | Out-Null; "refresh=`$LASTEXITCODE"
foreach (`$id in 'fcitx5-hangul', 'fcitx5-chewing') { & '$control' --packages-install `$id | Out-Null; "`$id=`$LASTEXITCODE" }
"@
& C:\t\driver.ps1
