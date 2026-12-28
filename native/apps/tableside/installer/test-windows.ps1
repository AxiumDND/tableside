# Run only on a disposable Windows CI runner: this installs and removes Tableside.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2.0

if ($env:GITHUB_ACTIONS -ne 'true') {
    throw 'This integration test is intended for a disposable GitHub Actions runner.'
}

$root = (Resolve-Path (Join-Path $PSScriptRoot '../../../..')).Path
$dm = @(Get-ChildItem (Join-Path $root 'native/apps/tableside/dist/Tableside_*-setup.exe'))
$player = @(Get-ChildItem (Join-Path $root 'native/apps/tableside-player/dist/Tableside-Player_*-setup.exe'))
if ($dm.Count -ne 1 -or $player.Count -ne 1) { throw 'Expected one DM installer and one player installer.' }

$temp = Join-Path $env:RUNNER_TEMP ('tableside-migration-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $temp | Out-Null

function Assert([bool]$Condition, [string]$Message) {
    if (-not $Condition) { throw "Assertion failed: $Message" }
}

function Run-Installer([string]$Path, [string]$Arguments = '/S') {
    $process = Start-Process -FilePath $Path -ArgumentList $Arguments -Wait -PassThru
    Assert ($process.ExitCode -eq 0) "$Path exited with $($process.ExitCode)"
}

function Put([string]$Path, [string]$Content) {
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $Path) | Out-Null
    [IO.File]::WriteAllText($Path, $Content)
}

$id = '1842ee24-d590-5fab-a545-f92c8f0db219'
$legacyKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$id"
$legacyInstall = "HKCU:\Software\$id"
$dmKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Tableside'

$legacyInstaller = Join-Path $temp 'Tableside-Setup-1.8.44.exe'
Invoke-WebRequest -UseBasicParsing -Uri 'https://github.com/AxiumDND/tableside/releases/download/v1.8.44/Tableside-Setup-1.8.44.exe' -OutFile $legacyInstaller

$campaign = Join-Path $temp 'My Campaign\campaign.json'
$userData = Join-Path $env:APPDATA 'Tableside'
$settings = Join-Path $userData 'settings.json'
Put $campaign '{"name":"Migration test"}'
Put $settings (@{ campaignFolder = (Split-Path -Parent $campaign) } | ConvertTo-Json)
$settingsHash = (Get-FileHash $settings).Hash

$old = Join-Path $temp 'Old Tableside'
Run-Installer $legacyInstaller "/S /currentuser /D=$old"
Assert (Test-Path (Join-Path $old 'resources\app.asar')) 'Electron installation exists'
Assert (Test-Path $legacyKey) 'Electron uninstall entry exists'

$book = Join-Path $old 'Additional Books\book.txt'
Put $book 'user book'

Run-Installer $player[0].FullName
Assert (Test-Path (Join-Path $old 'resources\app.asar')) 'Player installer keeps Electron DM'
Assert (Test-Path $legacyKey) 'Player installer keeps Electron registration'

Run-Installer $dm[0].FullName
Assert (-not (Test-Path (Join-Path $old 'Tableside.exe'))) 'Electron executable removed'
Assert (-not (Test-Path (Join-Path $old 'resources\app.asar'))) 'Electron application removed'
Assert (-not (Test-Path (Join-Path $old 'Uninstall Tableside.exe'))) 'Electron uninstaller removed'
Assert (-not (Test-Path $legacyKey)) 'Electron uninstall entry removed'
Assert (-not (Test-Path $legacyInstall)) 'Electron installation entry removed'
Assert ((Get-Content -Raw $book) -eq 'user book') 'Books inside old installation preserved'
Assert ((Get-FileHash $settings).Hash -eq $settingsHash) 'Settings preserved'
Assert ((Get-Content -Raw $campaign) -eq '{"name":"Migration test"}') 'Campaign preserved'

$newDirectory = (Get-Item 'HKCU:\Software\Tableside\Tableside').GetValue('')
Assert (Test-Path (Join-Path $newDirectory 'Tableside.exe')) 'Native DM installed'
Assert (Test-Path $dmKey) 'Native DM registered'

$shell = New-Object -ComObject WScript.Shell
$desktop = [Environment]::GetFolderPath('DesktopDirectory')
$shortcutPath = Join-Path $desktop 'Tableside.lnk'
if (Test-Path $shortcutPath) {
    $shortcut = $shell.CreateShortcut($shortcutPath)
    Assert ($shortcut.TargetPath -eq (Join-Path $newDirectory 'Tableside.exe')) 'Desktop shortcut opens native DM'
}

Run-Installer $player[0].FullName
Assert (Test-Path (Join-Path $newDirectory 'Tableside.exe')) 'Player installer keeps native DM'
Assert (Test-Path $dmKey) 'Player installer keeps native DM registration'

Run-Installer $dm[0].FullName
Assert (Test-Path (Join-Path $newDirectory 'Tableside.exe')) 'Native reinstall succeeds'
Assert ((Get-FileHash $settings).Hash -eq $settingsHash) 'Settings preserved after reinstall'

$bundledFFmpeg = Join-Path $newDirectory 'ffmpeg\ffmpeg.exe'
Assert (Test-Path $bundledFFmpeg) 'Native DM includes FFmpeg'
foreach ($notice in @('NOTICE.txt', 'LGPL-3.0.txt', 'GPL-3.0.txt')) {
    Assert (Test-Path (Join-Path $newDirectory "ffmpeg\$notice")) "Native DM includes FFmpeg $notice"
}
& $bundledFFmpeg -hide_banner -version
Assert ($LASTEXITCODE -eq 0) 'Installed FFmpeg runs'

Write-Output 'Windows migration integration test passed.'
