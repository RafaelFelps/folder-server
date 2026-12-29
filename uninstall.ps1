<#
.SYNOPSIS
    Uninstalls Folder Server for the current user.

.DESCRIPTION
    Closes the app, removes the firewall rule it created (this asks for administrator
    permission only if such a rule exists), the shortcuts, the saved settings, the
    Settings > Apps entry and the installation folder.

    The uninstaller made by Inno Setup runs it with -DataOnly, because it removes the entry and
    the folder by itself.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File "$env:LOCALAPPDATA\Programs\Folder Server\uninstall.ps1"
#>
param(
    [switch]$Quiet,
    [switch]$DataOnly,
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'Programs\Folder Server')
)

$ErrorActionPreference = 'Stop'

$AppName = 'Folder Server'
$RegKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\FolderServer'
$InstalledExe = Join-Path $InstallDir 'folder-server.exe'

Get-Process -Name 'folder-server' -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -eq $InstalledExe } |
    ForEach-Object {
        $_.CloseMainWindow() | Out-Null
        if (-not $_.WaitForExit(5000)) { $_.Kill() }
    }

# Firewall rules created by the app share the group "Folder Server". Removing them needs elevation.
$rules = Get-NetFirewallRule -Group $AppName -ErrorAction SilentlyContinue
if ($rules) {
    Write-Host 'Removing the firewall rule (Windows will ask for administrator permission)...'
    $cmd = "Get-NetFirewallRule -Group '$AppName' -ErrorAction SilentlyContinue | Remove-NetFirewallRule"
    try {
        Start-Process -FilePath powershell.exe -Verb RunAs -Wait -WindowStyle Hidden `
            -ArgumentList "-NoProfile -ExecutionPolicy Bypass -Command `"$cmd`""
    } catch {
        Write-Warning "The firewall rule was not removed. You can delete the '$AppName' rules in Windows Defender Firewall."
    }
}

$links = @(
    (Join-Path ([Environment]::GetFolderPath('Programs')) "$AppName.lnk"),
    (Join-Path ([Environment]::GetFolderPath('Desktop')) "$AppName.lnk")
)
foreach ($link in $links) {
    if (Test-Path -LiteralPath $link) { Remove-Item -LiteralPath $link -Force }
}

$config = Join-Path $env:APPDATA $AppName
if (Test-Path -LiteralPath $config) { Remove-Item -LiteralPath $config -Recurse -Force }

# Data kept by WebView2. Its processes can hold files for a moment after the app closes.
$webview = Join-Path $env:LOCALAPPDATA $AppName
for ($i = 0; $i -lt 10 -and (Test-Path -LiteralPath $webview); $i++) {
    if ($i -gt 0) { Start-Sleep -Milliseconds 500 }
    Remove-Item -LiteralPath $webview -Recurse -Force -ErrorAction SilentlyContinue
}

if ($DataOnly) { exit 0 }

if (Test-Path $RegKey) { Remove-Item -Path $RegKey -Recurse -Force }

if (Test-Path -LiteralPath $InstallDir) {
    # This script may be running from the install folder; PowerShell has already read it.
    Set-Location $env:TEMP
    Remove-Item -LiteralPath $InstallDir -Recurse -Force
}

if (-not $Quiet) {
    Write-Host "$AppName was uninstalled."
}
