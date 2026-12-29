<#
.SYNOPSIS
    Builds the release files into dist\: the installer and the portable zip.

.DESCRIPTION
    Needs the Rust toolchain (MSVC) and Inno Setup 6.3 or later (https://jrsoftware.org).
    The version comes from Cargo.toml.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File .\package.ps1
#>
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

$version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
if (-not $version) { throw 'Version not found in Cargo.toml.' }

$iscc = @(
    "${env:ProgramFiles(x86)}\Inno Setup *\ISCC.exe"
    "$env:ProgramFiles\Inno Setup *\ISCC.exe"
    "$env:LOCALAPPDATA\Programs\Inno Setup *\ISCC.exe"
) | ForEach-Object { Get-Item $_ -ErrorAction SilentlyContinue } | Select-Object -Last 1
if (-not $iscc) { throw 'Inno Setup was not found. Install it with: winget install JRSoftware.InnoSetup' }

cargo build --release --locked
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed.' }

if (Test-Path dist) { Remove-Item dist -Recurse -Force }
$portable = 'dist\portable\Folder Server'
New-Item -ItemType Directory -Force -Path $portable | Out-Null
Copy-Item target\release\folder-server.exe, installer\portable.txt $portable
Compress-Archive -Path $portable -DestinationPath "dist\folder-server-$version-portable.zip"
Remove-Item dist\portable -Recurse -Force

& $iscc.FullName /Qp "/DAppVersion=$version" installer\folder-server.iss
if ($LASTEXITCODE -ne 0) { throw 'The installer could not be built.' }

Get-ChildItem dist | Select-Object Name, Length
