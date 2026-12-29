# Installs, opens and uninstalls the files in dist\. Meant for CI: it removes the settings of
# the Folder Server installed for the current user.
$ErrorActionPreference = 'Stop'
$dist = Join-Path (Split-Path $PSScriptRoot) 'dist'
$setup = (Get-Item "$dist\folder-server-*-setup.exe").FullName
$zip = (Get-Item "$dist\folder-server-*-portable.zip").FullName

$installDir = "$env:LOCALAPPDATA\Programs\Folder Server"
$settings = "$env:APPDATA\Folder Server"
$webview = "$env:LOCALAPPDATA\Folder Server"
$startMenu = Join-Path ([Environment]::GetFolderPath('Programs')) 'Folder Server.lnk'
$uninstallKeys = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'

function Assert([bool]$Condition, [string]$What) {
    if (-not $Condition) { throw "FAILED: $What" }
    Write-Host "ok: $What"
}

function Test-Opens([string]$Exe) {
    $app = Start-Process $Exe -PassThru
    for ($i = 0; $i -lt 60 -and -not $app.HasExited -and $app.MainWindowTitle -ne 'Folder Server'; $i++) {
        Start-Sleep -Milliseconds 500
        $app.Refresh()
    }
    Start-Sleep -Seconds 5
    $app.Refresh()
    Assert (-not $app.HasExited -and $app.MainWindowTitle -eq 'Folder Server') "$Exe opens its window"
    $app
}

Write-Host '== Portable'
$dir = Join-Path $env:TEMP "folder-server-portable-$PID"
Expand-Archive $zip $dir
$app = Test-Opens "$dir\Folder Server\folder-server.exe"
Assert (Test-Path "$dir\Folder Server\data\webview") 'browser data stays in the portable folder'
Assert (-not (Test-Path $webview) -and -not (Test-Path $settings)) 'nothing is written to the user profile'
$app.Kill(); $app.WaitForExit()

Write-Host '== Installer'
# An older copy registered by install.ps1 must be replaced, not listed twice.
New-Item "$uninstallKeys\FolderServer" -Force | Out-Null
$p = Start-Process $setup '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -PassThru -Wait
Assert ($p.ExitCode -eq 0) 'setup finishes'
Assert (Test-Path "$installDir\folder-server.exe") 'the executable is installed'
Assert (Test-Path $startMenu) 'the Start Menu shortcut exists'
Assert (Test-Path "$uninstallKeys\FolderServer_is1") 'the app is listed in Installed apps'
Assert (-not (Test-Path "$uninstallKeys\FolderServer")) 'the entry of install.ps1 is gone'
Test-Opens "$installDir\folder-server.exe" | Out-Null
Assert (Test-Path $webview) 'browser data goes to the user profile'
New-Item $settings -ItemType Directory -Force | Out-Null
New-NetFirewallRule -DisplayName 'Folder Server (test)' -Group 'Folder Server' -Direction Inbound `
    -Action Allow -Protocol TCP -LocalPort 8000 -Program "$installDir\folder-server.exe" | Out-Null

Write-Host '== Uninstaller, with the app open'
$p = Start-Process "$installDir\unins000.exe" '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -PassThru -Wait
# The uninstaller continues in a temporary copy of itself for a moment.
for ($i = 0; $i -lt 60 -and (Test-Path $installDir); $i++) { Start-Sleep -Milliseconds 500 }
Assert (-not (Test-Path $installDir)) 'the install folder is removed'
Assert (-not (Test-Path $startMenu)) 'the shortcut is removed'
Assert (-not (Test-Path "$uninstallKeys\FolderServer_is1")) 'the Installed apps entry is removed'
Assert (-not (Test-Path $settings) -and -not (Test-Path $webview)) 'the saved data is removed'
Assert (-not (Get-NetFirewallRule -Group 'Folder Server' -ErrorAction SilentlyContinue)) 'the firewall rule is removed'
