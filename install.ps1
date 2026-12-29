<#
.SYNOPSIS
    Installs Folder Server for the current user (no administrator rights needed).

.DESCRIPTION
    Copies folder-server.exe to %LOCALAPPDATA%\Programs\Folder Server, creates Start Menu
    and Desktop shortcuts, and registers the app in Settings > Apps so it can be uninstalled
    from there. Builds the release executable first if it does not exist yet.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File .\install.ps1
    powershell -ExecutionPolicy Bypass -File .\install.ps1 -NoDesktopShortcut
#>
param(
    [string]$Source,
    [switch]$NoDesktopShortcut
)

$ErrorActionPreference = 'Stop'

$AppName = 'Folder Server'
$ExeName = 'folder-server.exe'
$RegKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\FolderServer'
$InstallDir = Join-Path $env:LOCALAPPDATA "Programs\$AppName"
$InstalledExe = Join-Path $InstallDir $ExeName
$StartMenuLink = Join-Path ([Environment]::GetFolderPath('Programs')) "$AppName.lnk"
$DesktopLink = Join-Path ([Environment]::GetFolderPath('Desktop')) "$AppName.lnk"

if (-not $Source) {
    $Source = Join-Path $PSScriptRoot "target\release\$ExeName"
    if (-not (Test-Path $Source)) {
        Write-Host 'Release build not found. Building it with cargo...'
        Push-Location $PSScriptRoot
        try {
            cargo build --release
            if ($LASTEXITCODE -ne 0) { throw 'cargo build failed.' }
        } finally {
            Pop-Location
        }
    }
}
if (-not (Test-Path $Source)) { throw "Executable not found: $Source" }

# Close a running copy so the file can be replaced.
Get-Process -Name 'folder-server' -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -eq $InstalledExe } |
    ForEach-Object {
        Write-Host 'Closing the running Folder Server...'
        $_.CloseMainWindow() | Out-Null
        if (-not $_.WaitForExit(5000)) { $_.Kill() }
    }

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
Copy-Item -LiteralPath $Source -Destination $InstalledExe -Force
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'uninstall.ps1') -Destination (Join-Path $InstallDir 'uninstall.ps1') -Force

$shell = New-Object -ComObject WScript.Shell
function New-Shortcut([string]$Path) {
    $link = $shell.CreateShortcut($Path)
    $link.TargetPath = $InstalledExe
    $link.WorkingDirectory = $InstallDir
    $link.IconLocation = "$InstalledExe,0"
    $link.Description = 'Share a folder on your local network'
    $link.Save()
}
New-Shortcut $StartMenuLink
if (-not $NoDesktopShortcut) { New-Shortcut $DesktopLink }

$version = (Get-Item $InstalledExe).VersionInfo.FileVersion
$sizeKb = [int][Math]::Ceiling((Get-ChildItem $InstallDir -File | Measure-Object Length -Sum).Sum / 1KB)
$uninstall = "powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$InstallDir\uninstall.ps1`""

# Replace a copy installed by the setup program, which uses the same folder.
if (Test-Path "${RegKey}_is1") { Remove-Item -Path "${RegKey}_is1" -Recurse -Force }
Remove-Item -Path (Join-Path $InstallDir 'unins*.*') -Include 'unins???.exe', 'unins???.dat' -Force

New-Item -Path $RegKey -Force | Out-Null
$values = @{
    DisplayName     = $AppName
    DisplayVersion  = $version
    Publisher       = $AppName
    DisplayIcon     = "$InstalledExe,0"
    InstallLocation = $InstallDir
    UninstallString = $uninstall
    QuietUninstallString = "$uninstall -Quiet"
}
foreach ($name in $values.Keys) {
    New-ItemProperty -Path $RegKey -Name $name -Value $values[$name] -PropertyType String -Force | Out-Null
}
foreach ($name in 'NoModify', 'NoRepair') {
    New-ItemProperty -Path $RegKey -Name $name -Value 1 -PropertyType DWord -Force | Out-Null
}
New-ItemProperty -Path $RegKey -Name 'EstimatedSize' -Value $sizeKb -PropertyType DWord -Force | Out-Null

Write-Host "$AppName $version installed to $InstallDir"
Write-Host 'Open it from the Start Menu or the Desktop shortcut.'
